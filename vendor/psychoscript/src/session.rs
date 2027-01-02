//! A session: a run whose top level returns functions, kept to call them again and again, and saved between calls as
//! any run is. And the zero-copy host functions, [`HostFunction::direct`](crate::HostFunction::direct), which work on
//! the program's own values through a [`HostCtx`].

use std::borrow::Cow;
use std::marker::PhantomData;
use std::sync::Arc;

use crate::accessors::Read;
use crate::object::Kind;
use crate::program::Program;
use crate::value::{Slot, Value};
use crate::vm::Vm;
use crate::{
    Code, CompiledModule, Data, Outcome, ProgramOptions, Runtime, Snapshot, SnapshotError,
    SuspendError,
};

/// What a session's run keeps: the value its top level returned, once it has.
#[derive(Default)]
pub(crate) struct SessionState {
    pub exports: Option<Value>,
}

/// A run kept to call the functions its top level returned ([`Runtime::session`]). Each call runs as a run does, with
/// the run's limits counting from the call, its async host calls driven to their end, and its value crossing back as
/// a run's result does; what the program keeps (its variables, its objects) stays from call to call. A failure that
/// ends a run (a limit, an interruption) leaves the session failed: every later call fails with it. Between calls it
/// saves as a suspended run does ([`Session::save`]), to continue in another process built from the same version.
pub struct Session {
    program: Program,
}

impl Session {
    pub(crate) fn start(rt: &Runtime, code: Code<'_>, options: &ProgramOptions) -> (Self, Outcome) {
        let mut program = Program::session(rt, code, options);
        let outcome = program.drive_session_start_guarded();
        if let (Err(failed), Some(vm)) = (&outcome.result, program.session_vm()) {
            vm.fatal
                .get_or_insert_with(|| (failed.kind.clone(), failed.message.to_run_text()));
        }
        (Self { program }, outcome)
    }

    pub(crate) fn restore(rt: &Runtime, state: &Snapshot) -> Result<Self, SnapshotError> {
        Program::restore_session(rt, state).map(|program| Self { program })
    }

    /// Calls the function the top level returned as `name`, with `args` as its arguments and what the top level
    /// returned as `this`, and runs until its value, awaited if a promise, has crossed back: its outcome, with what the
    /// run logged since the last outcome. Jobs and host calls the call leaves pending go on in later calls.
    pub fn call(&mut self, name: &str, args: &[Data]) -> Outcome {
        self.program
            .drive_session_guarded(|vm| call(vm, name, args))
    }

    /// Merges a precompiled [`CompiledModule`] into this session and executes it through the session
    /// driver without re-compiling. Loaded modules survive [`Session::save`] and
    /// [`Runtime::restore_session`].
    ///
    /// Each call appends and executes the module's bytecode, so embedder module loaders should
    /// cache module exports per specifier rather than repeatedly re-evaluating the same module.
    pub fn eval_compiled(&mut self, module: &CompiledModule) -> Outcome {
        self.program
            .drive_session_guarded(|vm| eval_compiled_in_session(vm, module))
    }

    /// Compiles `source` as a synchronous named module (respecting
    /// [`Limits::max_source_bytes`](crate::Limits::max_source_bytes)) and executes it in this
    /// session.
    pub fn eval_module(&mut self, source: &str, name: &str) -> Outcome {
        let Some(vm) = self.program.session_vm() else {
            return self.program.drive_session(|_| {});
        };
        if vm.fatal.is_some() {
            return self.program.drive_session(|_| {});
        }
        let limit = vm.limits.source_limit();
        let metadata = vm.host.run.metadata();
        let budget = self.program.compile_stack_bytes();
        match crate::run::compile_module_guarded(source, name, false, 0, None, limit, budget) {
            Ok(compiled) => self.eval_compiled(&compiled),
            Err(diag) => Outcome {
                result: Err(diag),
                warnings: Vec::new(),
                logs: Vec::new(),
                truncated: false,
                metadata,
            },
        }
    }

    /// The session's state as of its last call, which [`Runtime::restore_session`] continues. Fails while a host call
    /// that can't be saved is in flight, while the session reaches an active [`SuspendGuard`](crate::SuspendGuard) or
    /// live [`StreamingResponse`](crate::StreamingResponse) (as [`Suspender::suspend`](crate::Suspender::suspend)
    /// does), or once the session failed. The session goes on either way.
    pub fn save(&self) -> Result<Snapshot, SuspendError> {
        self.program.save_session()
    }

    /// Returns a detailed breakdown of approximate heap and VM-table bytes allocated by this
    /// session, or [`AllocatedBytes::default()`](crate::AllocatedBytes::default) if the session
    /// has no active VM (for example, after a startup failure). See
    /// [`AllocatedBytes`](crate::AllocatedBytes) for what is included and excluded.
    pub fn allocated_bytes(&self) -> crate::AllocatedBytes {
        let mut seen = std::collections::HashSet::new();
        self.allocated_bytes_dedup(&mut seen)
    }

    /// Returns a detailed breakdown of approximate heap and VM-table bytes allocated by this
    /// session, deduplicating shared `Arc` allocations (`ProtoMeta`, `FuncProto`, module sources,
    /// shared host globals/buffers) against `seen_shared` across multiple sessions.
    ///
    /// Pass a fresh `seen_shared` set for each measurement pass and keep all measured sessions
    /// alive until the pass finishes so freed heap addresses are never reused mid-pass. Returns
    /// [`AllocatedBytes::default()`](crate::AllocatedBytes::default) if the session has no active
    /// VM.
    pub fn allocated_bytes_dedup(
        &self,
        seen_shared: &mut std::collections::HashSet<usize>,
    ) -> crate::AllocatedBytes {
        match self.program.session_vm_ref() {
            Some(vm) => vm.allocated_bytes_dedup(seen_shared),
            None => crate::AllocatedBytes::default(),
        }
    }

    #[cfg(all(test, feature = "compiler"))]
    pub(crate) fn vm_ref(&self) -> Option<&Vm> {
        self.program.session_vm_ref()
    }
}

/// Sets up the call: a frame that calls the function and settles a promise with how it ended (as `Promise.try`
/// does), whose value crosses back as a program's result does.
fn call(vm: &mut Vm, name: &str, args: &[Data]) {
    let exports = vm
        .session
        .as_ref()
        .and_then(|s| s.exports)
        .unwrap_or(Value::Undef);
    let key = if !crate::strings::has_mark(name) {
        vm.atoms.intern(name)
    } else {
        vm.atoms
            .intern(&crate::strings::external_text(name.to_owned()))
    };
    // The host calls the session's functions: labeled ones too, as the values they are (`label_vm.rs`). The function
    // is called on the exports as they are, labels and all.
    #[cfg(feature = "labels")]
    let holder = vm.unlabel(&exports).0;
    #[cfg(not(feature = "labels"))]
    let holder = exports;
    let read = match holder {
        Value::Obj(_) => vm.op_read(&holder, key),
        _ => Ok(Read::Value(Value::Undef)),
    };
    #[cfg(feature = "labels")]
    let read = read.map(|r| match r {
        Read::Value(f) => Read::Value(vm.unlabel(&f).0),
        r => r,
    });
    let target = match read {
        Ok(Read::Value(f)) if vm.is_callable(&f) => Ok(f),
        Ok(Read::Value(_)) => {
            let message = format!("The session has no function {name}.");
            let e = vm.type_error(&message);
            vm.outcome.get_or_insert(Err(e));
            return;
        }
        Ok(Read::Getter(g)) => Err(g),
        Err(e) => {
            vm.outcome.get_or_insert(Err(e));
            return;
        }
    };
    let mut vals = Vec::with_capacity(args.len());
    for a in args {
        match crate::convert::from_data_bounded(vm, a) {
            Ok(v) => vals.push(v),
            Err(e) => {
                vm.outcome.get_or_insert(Err(e));
                return;
            }
        }
    }
    let p = vm.new_promise();
    if crate::cross::program_result(vm, Value::Obj(p)).is_err() {
        return;
    }
    let (u, z) = (Value::Undef, Value::Num(0.0));
    let entered = match target {
        Ok(f) => crate::promise::enter_settle(
            vm,
            u,
            crate::promise::TRY,
            Value::Obj(p),
            u,
            z,
            f,
            exports,
            &vals,
        ),
        Err(g) => {
            let name_val = vm.atom_val(key);
            crate::promise::enter_settle(
                vm,
                u,
                crate::promise::SESSION_GET,
                Value::Obj(p),
                name_val,
                z,
                g,
                exports,
                &vals,
            )
        }
    };
    match entered {
        Ok(_) => vm.take_entered(),
        Err(e) => vm.reject(p, e),
    }
}

/// Loads a precompiled module and drives its synchronous entry closure through `Promise.try`,
/// matching `call` so results, promises, limits, GC, and error stacks behave identically.
pub(crate) fn eval_compiled_in_session(vm: &mut Vm, module: &CompiledModule) {
    let entry_idx = match vm.load_module(module) {
        Ok(idx) => idx,
        Err(e) => {
            vm.outcome.get_or_insert(Err(e));
            return;
        }
    };
    let entry = make_module_entry(vm, entry_idx);
    let p = vm.new_promise();
    if crate::cross::program_result(vm, Value::Obj(p)).is_err() {
        return;
    }
    let (u, z) = (Value::Undef, Value::Num(0.0));
    let entered = crate::promise::enter_settle(
        vm,
        u,
        crate::promise::TRY,
        Value::Obj(p),
        u,
        z,
        entry,
        Value::Undef,
        &[],
    );
    match entered {
        Ok(_) => vm.take_entered(),
        Err(e) => vm.reject(p, e),
    }
}

pub(crate) fn make_module_entry(vm: &mut Vm, entry_idx: usize) -> Value {
    let proto = vm.protos[entry_idx].clone();
    let fp = vm.realm.function_proto;
    Value::Obj(vm.alloc(crate::object::Obj::new(
        Some(fp),
        Kind::Closure(Box::new(crate::object::Closure {
            scope: 0,
            proto,
            upvals: vm.no_upvals.clone(),
            this: Slot::UNDEF,
            home: Slot::UNDEF,
            fields: Slot::UNDEF,
        })),
    )))
}

// ---------- direct host functions ----------

/// Upper bound on pre-allocated capacity for [`HostCtx::object_with_capacity`] and
/// [`HostCtx::array_with_capacity`], guarding against allocation overflow aborts.
const MAX_PREALLOC_CAP: usize = 65_536;

/// A program value a [`HostFunction::direct`](crate::HostFunction::direct) call can use while it runs, and only then:
/// nothing collects the run's heap during a host call, and a `Val` can't outlive the call it was given to.
///
/// ```
/// use psychoscript::{HostFunction, Val};
/// let first = HostFunction::direct(|ctx, args| ctx.get_index(args.get(0), 0));
/// ```
///
/// ```compile_fail
/// use psychoscript::{HostFunction, Val};
/// static KEPT: std::sync::Mutex<Option<Val<'static>>> = std::sync::Mutex::new(None);
/// let keeps = HostFunction::direct(|_, args| {
///     *KEPT.lock().unwrap() = Some(args.get(0));
///     Ok(Val::undefined())
/// });
/// ```
#[derive(Clone, Copy)]
pub struct Val<'a> {
    /// Packed: in one word it is passed in a register, like a result of two.
    slot: Slot,
    /// Invariant in `'a`, so a value of one call can't be kept for another.
    scope: PhantomData<fn(&'a ()) -> &'a ()>,
}

impl std::fmt::Debug for Val<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Val").field("v", &self.v()).finish()
    }
}

impl<'a> Val<'a> {
    #[inline(always)]
    pub(crate) fn of(v: Value) -> Self {
        Self::of_slot(Slot::pack(v))
    }

    #[inline(always)]
    pub(crate) fn of_slot(slot: Slot) -> Self {
        Val { slot: if slot.is_uninit() { Slot::UNDEF } else { slot }, scope: PhantomData }
    }

    #[inline(always)]
    pub(crate) fn v(self) -> Value {
        self.slot.get()
    }

    #[inline(always)]
    pub(crate) fn slot(self) -> Slot {
        self.slot
    }

    pub fn undefined() -> Self {
        Self::of(Value::Undef)
    }

    pub fn null() -> Self {
        Self::of(Value::Null)
    }

    pub fn bool(b: bool) -> Self {
        Self::of(Value::Bool(b))
    }

    pub fn num(n: f64) -> Self {
        Self::of(Value::Num(n))
    }

    /// Maximum 48-bit payload storable in an opaque host token (`(1 << 48) - 1`).
    pub const MAX_TOKEN: u64 = crate::value::TOKEN_MASK;

    /// An opaque 48-bit host token packed inline into the NaN-boxed `Slot` (zero heap allocation).
    ///
    /// Masks `payload` to its low 48 bits (`payload & TOKEN_MASK`) in both debug and release
    /// builds; use [`Val::try_token`] to reject out-of-range payloads. Tokens serialize as `{}`
    /// under `JSON.stringify`, and snapshots reject runs holding reachable tokens.
    #[inline]
    pub fn token(payload: u64) -> Self {
        Self::of(Value::Token(payload & crate::value::TOKEN_MASK))
    }

    /// Checked version of [`Val::token`]: returns `None` if `payload > Val::MAX_TOKEN`.
    #[inline]
    pub fn try_token(payload: u64) -> Option<Self> {
        (payload <= crate::value::TOKEN_MASK).then(|| Self::of(Value::Token(payload)))
    }

    #[inline]
    pub fn is_undefined(self) -> bool {
        self.slot.is_undef()
    }

    #[inline]
    pub fn is_null(self) -> bool {
        self.slot == Slot::NULL
    }

    #[inline]
    pub fn as_bool(self) -> Option<bool> {
        match self.slot {
            Slot::TRUE => Some(true),
            Slot::FALSE => Some(false),
            _ => None,
        }
    }

    #[inline]
    pub fn as_f64(self) -> Option<f64> {
        self.slot.is_num().then(|| self.slot.f())
    }

    #[inline]
    pub fn as_token(&self) -> Option<u64> {
        match self.v() {
            Value::Token(payload) => Some(payload),
            _ => None,
        }
    }
}

/// The receiver and arguments of a direct host function's call.
#[derive(Clone, Copy)]
pub struct Args<'a> {
    this: Value,
    args: &'a [Value],
}

impl<'a> Args<'a> {
    pub(crate) fn new(this: Value, args: &'a [Value]) -> Self {
        Self { this, args }
    }

    pub fn this(&self) -> Val<'a> {
        Val::of(self.this)
    }

    pub fn len(&self) -> usize {
        self.args.len()
    }

    pub fn is_empty(&self) -> bool {
        self.args.is_empty()
    }

    /// The argument at `index`; undefined past the last.
    pub fn get(&self, index: usize) -> Val<'a> {
        Val::of(self.args.get(index).copied().unwrap_or(Value::Undef))
    }
}

/// Sentinel stored in [`HostCtx::atom_cache`] for an unoccupied slot.
const EMPTY_ATOM_SLOT: crate::strings::Atom = crate::strings::Atom::MAX;

/// Direct-mapped 8-slot index for [`HostCtx`]'s stack-resident ASCII atom cache.
#[inline]
fn atom_cache_slot(name: &str) -> usize {
    let bytes = name.as_bytes();
    let (b0, b_last) = match (bytes.first(), bytes.last()) {
        (Some(&a), Some(&b)) => (a, b),
        _ => (0, 0),
    };
    ((b0 as usize).wrapping_mul(31) ^ (b_last as usize) ^ ((b_last as usize) >> 3) ^ bytes.len())
        & 7
}

#[inline]
fn emit_own_key<'a>(
    atoms: &crate::strings::Strings,
    key: crate::strings::Atom,
    val: Val<'a>,
    f: &mut impl FnMut(&str, Val<'a>) -> Result<(), Val<'a>>,
) -> Result<(), Val<'a>> {
    let s_id = atoms.atom_str(key);
    if atoms.is_ascii(s_id) {
        f(atoms.get(s_id), val)
    } else {
        let name = crate::strings::host_text(atoms.get(s_id));
        f(&name, val)
    }
}

#[inline(always)]
fn shaped_slice(props: &crate::object::Props) -> Option<(crate::shape::ShapeId, &[Slot])> {
    match props {
        crate::object::Props::Shaped2 { shape, values } => Some((*shape, &values[..])),
        crate::object::Props::Shaped4 { shape, values } => Some((*shape, &values[..])),
        crate::object::Props::Shaped8 { shape, values } => Some((*shape, &values[..])),
        crate::object::Props::Shaped16 { shape, values } => Some((*shape, &values[..])),
        crate::object::Props::Shaped32 { shape, values } => Some((*shape, &values[..])),
        crate::object::Props::Shaped64 { shape, values } => Some((*shape, &values[..])),
        _ => None,
    }
}

#[inline]
fn for_each_own_shaped<'a, const ALL: bool>(
    shape: crate::shape::ShapeId,
    values: &[Slot],
    shapes: &crate::shape::ShapeTable,
    atoms: &crate::strings::Strings,
    f: &mut impl FnMut(&str, Val<'a>) -> Result<(), Val<'a>>,
) -> Result<bool, Val<'a>> {
    if shape.is_empty() {
        return Ok(true);
    }
    let desc = shapes.get(shape);
    let len = desc.keys.len();
    if len > 1
        && desc.keys.iter().enumerate().any(|(i, &(k, ()))| {
            !atoms.is_symbol(k)
                && (ALL || desc.flags_at(i) & crate::object::ENUMERABLE != 0)
                && atoms.index(k).is_some()
        })
    {
        return Ok(false);
    }
    for (i, (&(key, ()), &slot)) in desc.keys.iter().zip(&values[..len]).enumerate() {
        if atoms.is_symbol(key) || (!ALL && desc.flags_at(i) & crate::object::ENUMERABLE == 0) {
            continue;
        }
        emit_own_key(atoms, key, Val::of(slot.get()), f)?;
    }
    Ok(true)
}

/// A private, rooted example whose fields are undefined or the last short text there. Keeping a live shape
/// owner lets the collector reclaim and reuse other shape numbers freely.
#[derive(Clone)]
pub struct LiteralTemplate(crate::Pinned);

/// What a field of a literal is, for [`HostCtx::instantiate_literal`].
pub enum LiteralField<'a, 't> {
    Value(Val<'a>),
    Text(&'t str),
}

/// The run a direct host function's call is in: it reads and makes the program's values in place, as the program's
/// own code would.
pub struct HostCtx<'a> {
    vm: &'a mut Vm,
    /// Where the host's time in the call started; the program's time in a call the host makes is the program's.
    pub(crate) span: Option<crate::time::Instant>,
    /// 8-entry direct-mapped stack cache of ASCII property-key atoms (`EMPTY_ATOM_SLOT` = empty).
    atom_cache: [crate::strings::Atom; 8],
    /// The session's own entry, not one within it: no other context holds values.
    pub(crate) outermost: bool,
    collect: bool,
}

pub(crate) type DirectFn =
    dyn for<'a> Fn(&mut HostCtx<'a>, Args<'a>) -> Result<Val<'a>, Val<'a>> + Send + Sync;

/// Calls a direct host function as a synchronous one is called (`host::call_host`): it is the run's synchronous call
/// in progress, and the host's time is not the program's.
pub(crate) fn call_direct(
    vm: &mut Vm,
    f: Arc<DirectFn>,
    this: Value,
    args: &[Value],
    label: Option<String>,
) -> crate::vm::Res {
    let call = vm.host.next_call();
    let watched = label.is_some();
    if let Some(label) = label {
        vm.host.enter_sync(call, label);
    }
    let span = vm.host_span();
    let mut ctx = HostCtx::new(vm, span);
    let r = f(&mut ctx, Args { this, args });
    let (vm, span) = ctx.into_parts();
    vm.end_host_span(span);
    if watched {
        vm.host.leave_sync();
    }
    r.map(|v| v.v()).map_err(|e| e.v())
}

/// After a host class has ruled out a member, check the wrapper and
/// its usual two prototypes without invoking a getter or a proxy.
pub(crate) fn absent_field(vm: &Vm, mut id: crate::value::Id, name: &str) -> bool {
    if crate::strings::has_mark(name) || name == "stack" {
        return false;
    }
    let key = vm.atoms.lookup(name);
    for depth in 0..3 {
        let o = &vm.heap[id as usize];
        if !(matches!(o.kind, Kind::Ordinary) || depth == 0 && matches!(o.kind, Kind::HostObject(_)))
            || key.is_some_and(|k| o.props.find(k, &vm.shapes).is_some())
        {
            return false;
        }
        let Some(next) = o.proto() else { return true };
        id = next;
    }
    false
}

/// Whether nothing was written to a built-in prototype: the first write gives it property storage of its own.
fn is_untouched(vm: &Vm, id: crate::value::Id) -> bool {
    vm.heap.is_base_shared()
        || matches!(vm.heap[id as usize].props, crate::object::Props::Shared(_) | crate::object::Props::Boot(_))
}

/// Whether an object is an ordinary one that inherits from nothing but the `Object.prototype` it came with.
fn is_plain(vm: &Vm, id: crate::value::Id) -> bool {
    let obj = &vm.heap[id as usize];
    if !matches!(obj.kind, Kind::Ordinary) {
        return false;
    }
    let Some(proto) = obj.proto() else { return true };
    let root = &vm.heap[vm.realm.object_proto as usize];
    proto == vm.realm.object_proto
        && matches!(root.kind, Kind::Ordinary)
        && root.proto().is_none()
        && is_untouched(vm, proto)
}

/// A data property of a plain object, see [`HostCtx::get_data`].
fn plain_data(vm: &Vm, id: crate::value::Id, key: crate::strings::Atom) -> Option<Value> {
    if key == vm.names.stack {
        return None;
    }
    let obj = &vm.heap[id as usize];
    if let Some(p) = obj.props.prop(key, &vm.shapes) {
        let is_data = p.flags & (crate::object::ACCESSOR | crate::object::PENDING_STACK) == 0;
        return (is_data && !p.slot().is_uninit()).then(|| p.value());
    }
    let root = &vm.heap[vm.realm.object_proto as usize];
    (obj.proto().is_none() || root.props.find(key, &vm.shapes).is_none()).then_some(Value::Undef)
}

/// What a [`Look`](crate::Look) sees of a value.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen<'v> {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Text(Cow<'v, str>),
    /// One that has to be held to be used, and so needs an entry.
    Object,
}

impl<'v> crate::live_session::Look<'v> {
    /// See [`HostCtx::get_data`]; also the length of an array.
    pub fn data(self, of: crate::Root, name: &str) -> Option<Seen<'v>> {
        let vm = self.0;
        let id = self.object(of)?;
        if let Kind::Array(items) = &vm.heap[id as usize].kind {
            let is_dense = vm.heap[id as usize].flags & crate::object::SPARSE == 0;
            return (name == "length" && is_dense).then_some(Seen::Number(items.len() as f64));
        }
        if !is_plain(vm, id) {
            return None;
        }
        match vm.atoms.lookup(name) {
            _ if crate::strings::has_mark(name) => None,
            Some(key) => self.seen(plain_data(vm, id, key)?),
            None => Some(Seen::Undefined),
        }
    }

    /// See [`HostCtx::array_item`].
    pub fn array_item(self, of: crate::Root, index: u32) -> Option<Seen<'v>> {
        let o = &self.0.heap[self.object(of)? as usize];
        let Kind::Array(items) = &o.kind else { return None };
        let item = items.get(index as usize).filter(|i| o.flags & crate::object::SPARSE == 0 && !i.is_uninit())?;
        self.seen(item.get())
    }

    /// What a getter gives for a date with the time `ms`. `None` when the program has another one.
    pub fn date_field(self, ms: f64, name: &str) -> Option<f64> {
        crate::builtins::date::field(self.0, ms, name)
    }

    /// Whether two timestamps give the same local calendar fields, if all three getters are original.
    pub fn same_calendar_day(self, a: f64, b: f64) -> Option<bool> {
        crate::builtins::date::same_calendar_day(self.0, a, b)
    }

    /// Compare two plain dates using the same original getter. Neither call can replace the other method.
    pub fn same_date_field(self, a: crate::Root, b: crate::Root, name: &str) -> Option<bool> {
        use crate::builtins::date::{field_number, original_getter};
        let (a, b) = (self.plain_date(a)?, self.plain_date(b)?);
        let which = original_getter(self.0, name)?;
        Some(field_number(self.0, a, which) == field_number(self.0, b, which))
    }

    /// The time of a date without properties of its own.
    pub fn plain_date(self, of: crate::Root) -> Option<f64> {
        crate::builtins::date::plain_time(self.0, self.object(of)?)
    }

    fn object(self, root: crate::Root) -> Option<crate::value::Id> {
        let v = self.0.live.as_deref()?.get(root)?;
        let Value::Obj(id) = v else { return None };
        (!self.0.gc_is_doomed(v)).then_some(id)
    }

    fn seen(self, v: Value) -> Option<Seen<'v>> {
        let vm = self.0;
        Some(match v {
            Value::Undef => Seen::Undefined,
            Value::Null => Seen::Null,
            Value::Bool(b) => Seen::Bool(b),
            Value::Num(n) => Seen::Number(n),
            Value::Str(s) if vm.atoms.is_ascii(s) => Seen::Text(Cow::Borrowed(vm.text(s))),
            Value::Str(s) => Seen::Text(crate::strings::host_text(vm.text(s))),
            _ => Seen::Object,
        })
    }
}

impl<'a> HostCtx<'a> {
    pub(crate) fn new(vm: &'a mut Vm, span: Option<crate::time::Instant>) -> Self {
        vm.scope_values.clear();
        Self {
            vm,
            span,
            atom_cache: [EMPTY_ATOM_SLOT; 8],
            outermost: false,
            collect: false,
        }
    }

    /// A failure as the host gets it. A labeled value met where its labels can't go (`Vm::label_signal`) has no
    /// instruction here to finish it: the host gets the error it is.
    pub(crate) fn failure(&mut self, e: Value) -> Val<'a> {
        #[cfg(feature = "labels")]
        if let Value::Lbl(crate::label_vm::SIGNAL_ID) = e {
            self.vm.take_signal();
            return Val::of(self.vm.label_unsupported("This operation"));
        }
        Val::of(e)
    }

    pub(crate) fn into_parts(self) -> (&'a mut Vm, Option<crate::time::Instant>) {
        (self.vm, self.span)
    }

    #[inline]
    pub(crate) fn vm(&self) -> &Vm {
        self.vm
    }

    #[inline]
    pub(crate) fn vm_mut(&mut self) -> &mut Vm {
        self.vm
    }

    #[inline]
    fn cached_atom(&self, name: &str, slot: usize) -> Option<crate::strings::Atom> {
        let cand = self.atom_cache[slot];
        if (cand as usize) < self.vm.atoms.atoms_len() {
            let s_id = self.vm.atoms.atom_str(cand);
            if s_id != crate::strings::NO_ATOM
                && self.vm.atoms.is_ascii(s_id)
                && self.vm.atoms.get(s_id) == name
            {
                return Some(cand);
            }
        }
        None
    }

    pub(crate) fn key(&mut self, name: &str) -> crate::strings::Atom {
        let slot = atom_cache_slot(name);
        if let Some(cand) = self.cached_atom(name, slot) {
            self.vm.gc_shade_atom(cand);
            return cand;
        }
        let has_mark = crate::strings::has_mark(name);
        let text = match has_mark {
            false => Cow::Borrowed(name),
            true => Cow::Owned(crate::strings::external_text(name.to_owned())),
        };
        let atom = if self.vm.heap_meter.is_none() {
            self.vm.atoms.intern(&text)
        } else {
            let before = self.vm.atoms.map_len();
            let atom = self.vm.atoms.intern(&text);
            if self.vm.atoms.map_len() > before {
                self.vm.charge_heap(2 * text.len() as u64);
            }
            atom
        };
        if !has_mark && self.vm.atoms.is_ascii(self.vm.atoms.atom_str(atom)) {
            self.atom_cache[slot] = atom;
        }
        atom
    }

    /// `typeof v`.
    pub fn type_of(&self, v: Val<'a>) -> &'static str {
        self.vm.type_of(&self.plain(v))
    }

    /// The labels of `v` itself, with [`Runtime::labels`](crate::Runtime::labels) on: `None` when it has none. The
    /// other methods read a labeled value as the value itself (its text, bytes, keys, a call of it, a write to it),
    /// except that what [`HostCtx::get`] and [`HostCtx::get_index`] read from a labeled object carries its labels, as
    /// in the program. `Val`'s own methods don't see through labels: [`HostCtx::unlabel`] first.
    #[cfg(feature = "labels")]
    pub fn labels(&self, v: Val<'a>) -> Option<crate::Labels> {
        match self.vm.set_of(&v.v()) {
            0 => None,
            set => Some(self.vm.labels_of(set)),
        }
    }

    /// `v` with `labels` added to its own, for the program to carry; as it is in a run with labels off.
    #[cfg(feature = "labels")]
    pub fn label(&mut self, v: Val<'a>, labels: &crate::Labels) -> Val<'a> {
        let set = self.vm.intern_labels(labels);
        Val::of(self.vm.relabel(v.v(), set))
    }

    /// The host's explicit declassification: `v` without its own labels (those of what it holds stay). A direct
    /// function that returns it hands the program the same value, unlabeled.
    #[cfg(feature = "labels")]
    pub fn unlabel(&self, v: Val<'a>) -> Val<'a> {
        Val::of(self.vm.unlabel(&v.v()).0)
    }

    /// `v` as the value itself, without its labels: what the methods that read a value take.
    #[inline]
    fn plain(&self, v: Val<'a>) -> Value {
        #[cfg(feature = "labels")]
        if let Value::Lbl(_) = v.v() {
            return self.vm.unlabel(&v.v()).0;
        }
        v.v()
    }

    pub fn is_array(&self, v: Val<'a>) -> bool {
        matches!(self.plain(v), Value::Obj(id) if matches!(self.vm.heap[id as usize].kind, Kind::Array(_)))
    }

    /// A string's text, borrowed from the run; an unpaired surrogate reads as U+FFFD.
    pub fn text(&self, v: Val<'a>) -> Option<Cow<'_, str>> {
        match self.plain(v) {
            Value::Str(s) => {
                let raw = self.vm.text(s);
                if self.vm.atoms.is_ascii(s) {
                    Some(Cow::Borrowed(raw))
                } else {
                    Some(crate::strings::host_text(raw))
                }
            }
            _ => None,
        }
    }

    /// Borrows a string's UTF-8 text without allocation when possible and passes it to `f`;
    /// returns `None` for non-strings. Unpaired surrogates read as U+FFFD (as [`HostCtx::text`]).
    #[inline]
    pub fn with_str<R>(&self, v: Val<'a>, f: impl FnOnce(&str) -> R) -> Option<R> {
        let Value::Str(s) = self.plain(v) else {
            return None;
        };
        let raw = self.vm.text(s);
        if self.vm.atoms.is_ascii(s) {
            return Some(f(raw));
        }
        match crate::strings::host_text(raw) {
            Cow::Borrowed(text) => Some(f(text)),
            Cow::Owned(text) => Some(f(&text)),
        }
    }

    /// The bytes of a typed array, an `ArrayBuffer` or a `DataView`, in place.
    pub fn bytes(&self, v: Val<'a>) -> Option<&[u8]> {
        match self.plain(v) {
            Value::Obj(id) => match &self.vm.heap[id as usize].kind {
                Kind::Bytes(b) => Some(b.data(self.vm)),
                _ => None,
            },
            _ => None,
        }
    }

    /// [`HostCtx::bytes`], to write.
    pub fn bytes_mut(&mut self, v: Val<'a>) -> Option<&mut [u8]> {
        match self.plain(v) {
            Value::Obj(id) => match &self.vm.heap[id as usize].kind {
                Kind::Bytes(b) => {
                    let b = **b;
                    Some(b.data_mut(self.vm))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether it is an object without internal state: a literal or an instance of a class, but no array, function,
    /// date or the like.
    pub fn is_ordinary(&self, v: Val<'a>) -> bool {
        matches!(self.plain(v), Value::Obj(id) if matches!(self.vm.heap[id as usize].kind, Kind::Ordinary))
    }

    /// Whether both are the same object.
    pub fn is_same_object(&self, a: Val<'a>, b: Val<'a>) -> bool {
        matches!((self.plain(a), self.plain(b)), (Value::Obj(a), Value::Obj(b)) if a == b)
    }

    /// Whether both are the same string of the run, not only the same text.
    pub fn is_same_string(&self, a: Val<'a>, b: Val<'a>) -> bool {
        matches!((a.v(), b.v()), (Value::Str(a), Value::Str(b)) if a == b)
    }

    pub fn string(&mut self, s: &str) -> Val<'a> {
        Val::of(match crate::strings::has_mark(s) {
            false => self.vm.string_of_str(s),
            true => self
                .vm
                .string_val(crate::strings::external_text(s.to_owned())),
        })
    }

    /// A new empty object.
    pub fn object(&mut self) -> Val<'a> {
        Val::of(Value::Obj(self.vm.new_object()))
    }

    /// A fresh object with ordinary own fields, defined in order as in a literal.
    /// In particular a setter inherited from Object.prototype is never called.
    pub fn object_literal<K: AsRef<str>>(&mut self, fields: &[(K, Val<'a>)]) -> Val<'a> {
        let obj = self.object_with_capacity(fields.len());
        let Value::Obj(id) = obj.v() else { unreachable!() };
        for (name, value) in fields {
            let key = self.key(name.as_ref());
            if self.vm.heap.marking {
                self.vm.gc_shade_value(value.v());
            }
            self.vm.define(id, key, value.v());
        }
        obj
    }

    /// Prepare the own fields of a closed literal without retaining any of
    /// its evaluated values. Repeated names and dictionary shapes use the
    /// regular definition path.
    pub fn literal_template<K: AsRef<str>>(&mut self, names: &[K]) -> Option<LiteralTemplate> {
        self.record_template(names, 0)
    }

    /// Like a literal, with a prefix of non-enumerable, non-writable and
    /// non-configurable own properties for host records.
    pub fn record_template<K: AsRef<str>>(
        &mut self,
        names: &[K],
        fixed: usize,
    ) -> Option<LiteralTemplate> {
        if !(2..=crate::shape::MAX_SHAPE_LEN).contains(&names.len()) || fixed > names.len() {
            return None;
        }
        let obj = self.object_with_capacity(names.len());
        let Value::Obj(id) = obj.v() else { unreachable!() };
        for (i, name) in names.iter().enumerate() {
            let key = self.key(name.as_ref());
            if i < fixed {
                self.vm.define_flags(id, key, Value::Undef, crate::object::FIXED);
            } else {
                self.vm.define(id, key, Value::Undef);
            }
        }
        let props = &self.vm.heap[id as usize].props;
        if props.shape_id().is_none() || props.len(&self.vm.shapes) != names.len() {
            return None;
        }
        self.pin(obj).map(LiteralTemplate)
    }

    /// A fresh object, including fresh writable storage, in literal order. None unless there is a value for each field.
    ///
    /// The template remembers its last short strings, for most fields of a literal that is evaluated again have the
    /// same text.
    pub fn instantiate_literal<T>(
        &mut self,
        template: &LiteralTemplate,
        fields: &[T],
        mut convert: impl for<'t> FnMut(&mut Self, &'t T) -> LiteralField<'a, 't>,
    ) -> Option<Val<'a>> {
        const LONGEST: usize = 64;
        let Value::Obj(of) = self.get_root(template.0.root())?.v() else {
            return None;
        };
        let props = &self.vm.heap[of as usize].props;
        if fields.len() != props.len(&self.vm.shapes) {
            return None;
        }
        let mut props = props.clone();
        let (_, values) = props.shaped_parts_mut()?;
        for (i, (slot, field)) in values.iter_mut().zip(fields).enumerate() {
            let v = match convert(self, field) {
                LiteralField::Value(v) => v.v(),
                LiteralField::Text(s) => match slot.get() {
                    Value::Str(last) if self.vm.atoms.get(last) == s && !crate::strings::has_mark(s) => {
                        Value::Str(last)
                    }
                    _ => {
                        let v = self.string(s).v();
                        if s.len() <= LONGEST {
                            if self.vm.heap.marking {
                                self.vm.gc_shade_value(v);
                            }
                            let vm = &mut *self.vm;
                            vm.heap[of as usize].props.set_value_at(i, v, &vm.shapes);
                        }
                        v
                    }
                },
            };
            if self.vm.heap.marking {
                self.vm.gc_shade_value(v);
            }
            self.vm.heap.mark_contained(v);
            *slot = Slot::pack(v);
        }
        let id = self.vm.new_object();
        self.vm.heap[id as usize].props = props;
        Some(Val::of(Value::Obj(id)))
    }

    /// A new empty object with pre-reserved capacity for up to `cap` own properties (clamped to
    /// 65,536 to prevent host allocation aborts; the object still grows normally past that).
    pub fn object_with_capacity(&mut self, cap: usize) -> Val<'a> {
        let cap = cap.min(MAX_PREALLOC_CAP);
        let id = self.vm.new_object();
        if cap != 0 {
            self.vm.heap[id as usize].props.reserve_exact(cap);
        }
        Val::of(Value::Obj(id))
    }

    /// A new object with prototype `proto` (an object, or null) whose keys missing from it and its prototypes are
    /// the host's: reading one calls `get` with the object as `this`, the key's text and `computed`, writing one
    /// calls `set` with the key, the value and `computed` (without `set`, a write makes an own property as usual).
    /// `computed` is `false` for a static name (`items.name`) and `true` for a bracket key (`items["name"]`,
    /// `items[0]`, `items[expr]`), so a host can tell the two apart. A symbol key is never the host's. Keyed or
    /// indexed access to a host's collections: `items["name"]`, `items[0]`. `get` and `set` are host functions (a
    /// program function is called the same way, inline).
    ///
    /// There is no `delete` hook here, so deleting a missing non-symbol key fails deletion and throws `TypeError`
    /// (PsychoScript is always strict mode). To take deletes, use
    /// [`host_items_with_delete`](Self::host_items_with_delete). An own property or a symbol key still deletes
    /// normally.
    pub fn host_items(
        &mut self,
        proto: Val<'a>,
        get: Val<'a>,
        set: Val<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        self.host_items_with_delete(proto, get, set, Val::undefined())
    }

    /// [`host_items`](Self::host_items) with a host `delete`: deleting a key that neither the object nor its
    /// prototypes have calls `delete(key, computed)` with the object as `this`; `computed` is `false` for
    /// `delete items.name` and `true` for `delete items["name"]`. A truthy return deletes (the program sees
    /// `true`), a falsy one throws `TypeError`, and an error `delete` throws propagates unchanged. Own properties
    /// and symbol keys delete normally without the hook.
    ///
    /// `set` and `delete` may each be undefined or null for none; otherwise they must be functions.
    pub fn host_items_with_delete(
        &mut self,
        proto: Val<'a>,
        get: Val<'a>,
        set: Val<'a>,
        delete: Val<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        let proto = match proto.v() {
            Value::Obj(id) => Some(id),
            Value::Null => None,
            _ => return Err(self.error("host_items: the prototype must be an object or null")),
        };
        if !self.vm.is_callable(&get.v()) {
            return Err(self.error("host_items: get must be a function"));
        }
        let set = if set.is_undefined() || set.is_null() {
            Value::Undef
        } else if self.vm.is_callable(&set.v()) {
            set.v()
        } else {
            return Err(self.type_error("host_items: set must be a function"));
        };
        let delete = if delete.is_undefined() || delete.is_null() {
            Value::Undef
        } else if self.vm.is_callable(&delete.v()) {
            delete.v()
        } else {
            return Err(self.type_error("host_items: delete must be a function"));
        };
        if self.vm.heap.marking {
            if let Some(pid) = proto {
                self.vm.gc_shade_value(Value::Obj(pid));
            }
            self.vm.gc_shade_value(get.v());
            self.vm.gc_shade_value(set);
            self.vm.gc_shade_value(delete);
        }
        let obj = crate::object::Obj::new(proto, Kind::HostItems(Box::new([get.v(), set, delete])));
        Ok(Val::of(Value::Obj(self.vm.alloc(obj))))
    }

    /// A new array of `items`.
    pub fn array(&mut self, items: &[Val<'a>]) -> Val<'a> {
        let mut slots = Vec::with_capacity(items.len());
        slots.extend(items.iter().map(|v| Slot::pack(v.v())));
        if !slots.is_empty() {
            self.vm.heap.mark_contained_slots(&slots);
        }
        Val::of(self.vm.new_array_marked_slots(slots))
    }

    /// Convert a dense literal directly into its final backing slots.
    pub fn array_from<T>(
        &mut self,
        items: &[T],
        mut convert: impl FnMut(&mut Self, &T) -> Val<'a>,
    ) -> Val<'a> {
        let slots = items
            .iter()
            .map(|v| Slot::pack(convert(self, v).v()))
            .collect::<Vec<_>>();
        self.vm.heap.mark_contained_slots(&slots);
        Val::of(self.vm.new_array_marked_slots(slots))
    }

    /// A new empty array with pre-reserved backing capacity for up to `cap` elements (clamped to
    /// 65,536 to prevent host allocation aborts; the array still grows normally past that).
    pub fn array_with_capacity(&mut self, cap: usize) -> Val<'a> {
        Val::of(
            self.vm
                .new_array_marked_slots(Vec::with_capacity(cap.min(MAX_PREALLOC_CAP))),
        )
    }

    /// Returns the length of a dense JS array in O(1), without interning `"length"` or invoking JS.
    ///
    /// Returns `None` for non-arrays, doomed slots, or sparse arrays (`SPARSE` flag set) so callers
    /// fall back to [`HostCtx::get`] (`"length"`) for full ECMA-262 compliance.
    #[inline]
    pub fn array_len(&self, v: Val<'a>) -> Option<usize> {
        let Value::Obj(id) = self.plain(v) else {
            return None;
        };
        let idx = id as usize;
        if idx >= self.vm.heap.len() || self.vm.gc_is_doomed(Value::Obj(id)) {
            return None;
        }
        let obj = &self.vm.heap[idx];
        if obj.flags & crate::object::SPARSE != 0 {
            return None;
        }
        match &obj.kind {
            Kind::Array(items) => Some(items.len()),
            _ => None,
        }
    }

    /// Read an existing element of a dense array. A hole or a missing index
    /// can resolve to an inherited getter, so leave both to normal lookup.
    pub fn array_item(&self, array: Val<'a>, index: u32) -> Option<Val<'a>> {
        let Value::Obj(id) = array.v() else { return None };
        if index as usize >= self.array_len(array)? {
            return None;
        }
        let Kind::Array(items) = &self.vm.heap[id as usize].kind else {
            return None;
        };
        let item = items[index as usize];
        (!item.is_uninit()).then(|| Val::of(item.get()))
    }

    /// `o[name]`, as the program reads it: a getter runs, and a failure is what it throws.
    pub fn get(&mut self, o: Val<'a>, name: &str) -> Result<Val<'a>, Val<'a>> {
        #[cfg(feature = "labels")]
        if let Value::Lbl(_) = o.v() {
            let (inner, set) = self.vm.unlabel(&o.v());
            let v = self.get(Val::of(inner), name)?;
            return Ok(Val::of(self.vm.relabel(v.v(), set)));
        }
        if let Some(v) = self.get_data(o, name) {
            return Ok(v);
        }
        let key = self.key(name);
        let read = self.vm.op_read(&o.v(), key).map_err(|e| self.failure(e))?;
        self.read(o, read)
    }

    /// Read an ordinary data property without calling a getter or host hook.
    /// An absent property is `Some(undefined)` only when the prototype rules it
    /// out as well. `None` leaves the entire read to the caller.
    pub fn get_data(&mut self, o: Val<'a>, name: &str) -> Option<Val<'a>> {
        if let Value::Obj(id) = o.v()
            && (id as usize) < self.vm.heap.len()
            && !self.vm.gc_is_doomed(o.v())
        {
            let slot = atom_cache_slot(name);
            let cached = self.cached_atom(name, slot);
            if (cached.is_some() || !crate::strings::has_mark(name)) && is_plain(self.vm, id) {
                let key = match cached {
                    Some(k) => k,
                    None => match self.vm.atoms.lookup(name) {
                        Some(k) => {
                            if self.vm.atoms.is_ascii(self.vm.atoms.atom_str(k)) {
                                self.atom_cache[slot] = k;
                            }
                            k
                        }
                        None => {
                            // Atom does not exist in the VM, so neither `obj` nor
                            // `Object.prototype` can have it; avoid interning
                            // transient/optional prop names.
                            return Some(Val::undefined());
                        }
                    },
                };
                return plain_data(self.vm, id, key).map(Val::of);
            }
        }
        None
    }

    /// A real Date with its normal identity. Refuse a replacement constructor
    /// before consulting the session clock.
    pub fn numeric_date(&mut self, ms: Option<f64>) -> Option<Val<'a>> {
        crate::builtins::date::construct_numeric(self.vm, ms).map(Val::of)
    }

    /// An ordinary Date inheriting a specific host method. Do not look up
    /// either the method or a global through user code.
    pub fn has_date_method(&self, value: Val<'a>, name: &str, method: u64) -> bool {
        let Value::Obj(id) = self.plain(value) else { return false };
        let vm = &self.vm;
        let o = &vm.heap[id as usize];
        matches!(o.kind, Kind::Date(_))
            && o.props.is_empty()
            && o.proto() == Some(vm.realm.std.date)
            && crate::builtins::native_method(vm, vm.realm.std.date, name)
                .is_some_and(|(id, _)| vm.object_id(id) == Some(method))
    }

    /// Can the host omit construction of a temporary record that would use
    /// Object.defineProperty and ordinary assignments? An inherited setter
    /// or a changed global can make the construction observable.
    pub fn pristine_record_writes(&self, object: u64, define: u64) -> bool {
        let vm = &self.vm;
        let Some(key) = vm.atoms.lookup("Object") else { return false };
        let Some(&Value::Obj(id)) = vm.global_map.get(&key) else { return false };
        let base = &vm.heap[vm.realm.object_proto as usize];
        vm.object_id(id) == Some(object)
            && matches!(base.kind, Kind::Ordinary)
            && base.proto().is_none()
            && is_untouched(vm, vm.realm.object_proto)
            && crate::builtins::native_method(vm, id, "defineProperty")
                .is_some_and(|(id, _)| vm.object_id(id) == Some(define))
    }

    /// A date, whatever became of the global `Date`.
    pub fn date(&mut self, ms: f64) -> Val<'a> {
        Val::of(crate::builtins::date::new_date(self.vm, crate::builtins::date::time_clip(ms)))
    }

    /// The time of a date.
    pub fn date_ms(&self, value: Val<'a>) -> Option<f64> {
        crate::builtins::date::time_of(self.vm, &value.v())
    }

    /// A date whose setters call `owner` with the new time. Needs [`HostCtx::own_dates`].
    pub fn owned_date(&mut self, ms: f64, owner: Val<'a>) -> Val<'a> {
        Val::of(crate::builtins::date::owned(self.vm, ms, owner.v()))
    }

    /// Keeps the owners of dates in this `WeakMap`.
    pub fn own_dates(&mut self, owners: &crate::Pinned) {
        self.vm.live.as_mut().expect("pinned by a session").date_owners = Some(owners.root());
    }

    /// Calls a setter dates come with. `None` when the program has another one, the date has properties, or it is one
    /// of [`HostCtx::own_dates`].
    pub fn change_date(&mut self, value: Val<'a>, name: &str, args: &[f64]) -> Option<f64> {
        let Value::Obj(id) = self.plain(value) else { return None };
        crate::builtins::date::change(self.vm, id, name, args)
    }

    /// Check the method itself. A host can extend String.prototype without
    /// replacing these methods. Never run an accessor to get the function.
    pub fn original_string_method(&self, name: &str) -> bool {
        crate::builtins::string::original_method(self.vm, name)
    }

    /// What `text.replace(new RegExp(pattern, flags), template)` gives, or none when nothing matches. `None` for all
    /// that takes more than a short ASCII text, and when the program has another `replace`.
    pub fn replace_text(
        &mut self,
        text: &str,
        pattern: &str,
        flags: &str,
        template: &str,
    ) -> Option<Option<String>> {
        if !self.original_string_method("replace") {
            return None;
        }
        crate::builtins::regexp::replace_text(self.vm, text, pattern, flags, template)
    }

    /// The length after `array.push(value)`. `None` if more than that could happen, and then nothing did.
    pub fn push_data(&mut self, array: Val<'a>, value: Val<'a>) -> Option<usize> {
        let Value::Obj(id) = array.v() else { return None };
        let len = self.array_len(array)?;
        let obj = &self.vm.heap[id as usize];
        if obj.flags != 0
            || obj.proto() != Some(self.vm.realm.array_proto)
            || !obj.props.is_empty()
            || !crate::builtins::array::has_original_push(self.vm)
        {
            return None;
        }
        self.array_push(array, value).ok()?.then_some(len + 1)
    }

    /// `array.find(item => item[field] === key)` on dense records only.
    /// No getters, prototype hooks or calls may run before a refusal.
    pub fn find_data(
        &mut self,
        array: Val<'a>,
        field: &str,
        key: Val<'a>,
    ) -> Option<Val<'a>> {
        let Value::Obj(id) = array.v() else { return None };
        let len = self.array_len(array)?;
        let obj = &self.vm.heap[id as usize];
        let proto = self.vm.realm.array_proto;
        // Leave long loops to the VM's interrupt checks.
        if len > 64
            || obj.proto() != Some(proto)
            || !obj.props.is_empty()
            || !is_untouched(self.vm, proto)
        {
            return None;
        }
        for i in 0..len {
            let Kind::Array(items) = &self.vm.heap[id as usize].kind else {
                return None;
            };
            let slot = *items.get(i)?;
            if slot.is_uninit() {
                return None;
            }
            let item = Val::of(slot.get());
            let value = self.get_data(item, field)?;
            if self.vm.strict_eq(&value.v(), &key.v()) {
                return Some(item);
            }
        }
        Some(Val::undefined())
    }

    /// ToBoolean also handles heap primitives such as zero BigInt.
    pub fn truthy(&self, value: Val<'a>) -> bool {
        self.vm.truthy(&value.v())
    }

    /// `o[name] = v`, as the program writes it: a setter runs, a frozen object or a read-only property refuses it.
    pub fn set(&mut self, o: Val<'a>, name: &str, v: Val<'a>) -> Result<(), Val<'a>> {
        let o = Val::of(self.plain(o));
        let key = self.key(name);
        if let Value::Obj(id) = o.v()
            && (id as usize) < self.vm.heap.len()
            && !self.vm.gc_is_doomed(o.v())
            && !self.vm.gc_is_doomed(v.v())
        {
            let (ordinary_writable, proto) = {
                let obj = &self.vm.heap[id as usize];
                (
                    matches!(obj.kind, Kind::Ordinary)
                        && obj.flags
                            & (crate::object::FROZEN
                                | crate::object::SEALED
                                | crate::object::NON_EXTENSIBLE)
                            == 0,
                    obj.proto(),
                )
            };
            if ordinary_writable {
                let found = self.vm.heap[id as usize].props.find(key, &self.vm.shapes);
                match found {
                    Some(i) => {
                        if let Some(p) = self.vm.heap[id as usize].props.get_at(i, &self.vm.shapes)
                            && p.flags & (crate::object::ACCESSOR | crate::object::WRITABLE)
                                == crate::object::WRITABLE
                            && !p.slot().is_uninit()
                        {
                            if v.v().may_hold_obj() {
                                self.vm
                                    .reject_circular(id, &v.v(), "Object assignment result")
                                    .map_err(|e| self.failure(e))?;
                                self.vm.heap.mark_contained(v.v());
                            }
                            if self.vm.heap.marking {
                                self.vm.gc_shade_atom(key);
                                self.vm.gc_shade_value(v.v());
                            }
                            self.vm.guard(id, key);
                            self.vm.heap[id as usize].props.set_value_clear_pending_at(
                                i,
                                v.v(),
                                &self.vm.shapes,
                            );
                            return Ok(());
                        }
                    }
                    None => {
                        let op_id = self.vm.realm.object_proto;
                        let clean_proto = proto.is_none()
                            || (proto == Some(op_id) && {
                                let op_obj = &self.vm.heap[op_id as usize];
                                matches!(op_obj.kind, Kind::Ordinary)
                                    && op_obj.proto().is_none()
                                    && op_obj.props.find(key, &self.vm.shapes).is_none()
                            });
                        if clean_proto {
                            if v.v().may_hold_obj() {
                                self.vm
                                    .reject_circular(id, &v.v(), "Object assignment result")
                                    .map_err(|e| self.failure(e))?;
                                self.vm.heap.mark_contained(v.v());
                            }
                            if self.vm.heap.marking {
                                self.vm.gc_shade_atom(key);
                                self.vm.gc_shade_value(v.v());
                            }
                            self.vm.guard(id, key);
                            self.vm.heap[id as usize].props.push_new(
                                key,
                                v.v(),
                                crate::object::DEFAULT_FLAGS,
                                &mut self.vm.shapes,
                            );
                            if self.vm.heap_meter.is_some() {
                                self.vm.charge_heap(crate::heap::PROPERTY_BYTES);
                            }
                            return Ok(());
                        }
                    }
                }
            }
        }
        self.vm
            .check_assignment_at(&o.v(), key, &v.v())
            .map_err(|e| self.failure(e))?;
        let before = match o.v() {
            Value::Obj(id) if self.vm.heap_meter.is_some() => {
                Some((id, self.vm.heap[id as usize].props.len(&self.vm.shapes)))
            }
            _ => None,
        };
        let setter = self
            .vm
            .op_write(&o.v(), key, v.v(), false)
            .map_err(|e| self.failure(e))?;
        if let Some((id, before_len)) = before {
            self.vm.charge_props(id, before_len);
        }
        self.write(o, setter, v)
    }

    /// `o[index]`, as [`HostCtx::get`].
    pub fn get_index(&mut self, o: Val<'a>, index: u32) -> Result<Val<'a>, Val<'a>> {
        #[cfg(feature = "labels")]
        if let Value::Lbl(_) = o.v() {
            let (inner, set) = self.vm.unlabel(&o.v());
            let v = self.get_index(Val::of(inner), index)?;
            return Ok(Val::of(self.vm.relabel(v.v(), set)));
        }
        if let Value::Obj(id) = o.v()
            && (id as usize) < self.vm.heap.len()
            && !self.vm.gc_is_doomed(o.v())
        {
            let i = index as usize;
            match &self.vm.heap[id as usize].kind {
                Kind::Array(items) if index < u32::MAX => {
                    if let Some(&s) = items.get(i)
                        && !s.is_uninit()
                    {
                        return Ok(Val::of(s.get()));
                    }
                }
                Kind::Bytes(b) if b.elem.has_elements() && !b.elem.is_big() => {
                    let b = **b;
                    return Ok(Val::of(b.num(self.vm, i).map_or(Value::Undef, Value::Num)));
                }
                _ => {}
            }
        }
        let key = Value::Num(index as f64);
        let read = self
            .vm
            .op_read_elem(&o.v(), &key)
            .map_err(|e| self.failure(e))?;
        self.read(o, read)
    }

    /// `o[index] = v`, as [`HostCtx::set`]: a typed array converts and stores the number, an array grows.
    pub fn set_index(&mut self, o: Val<'a>, index: u32, v: Val<'a>) -> Result<(), Val<'a>> {
        let o = Val::of(self.plain(o));
        if let Value::Obj(id) = o.v()
            && (id as usize) < self.vm.heap.len()
            && !self.vm.gc_is_doomed(o.v())
            && !self.vm.gc_is_doomed(v.v())
        {
            let i = index as usize;
            let obj = &self.vm.heap[id as usize];
            match (&obj.kind, v.v()) {
                (Kind::Bytes(b), Value::Num(x)) if b.elem.has_elements() && !b.elem.is_big() => {
                    let b = **b;
                    b.set_num(self.vm, i, x);
                    return Ok(());
                }
                (Kind::Array(items), _)
                    if obj.flags == 0
                        && !v.v().may_hold_obj()
                        && !self.vm.heap.marking
                        && index < u32::MAX
                        && i < items.len()
                        && !items[i].is_uninit() =>
                {
                    if let Kind::Array(items) = &mut self.vm.heap[id as usize].kind {
                        items[i] = Slot::pack(v.v());
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
        let key = Value::Num(index as f64);
        self.vm
            .check_assignment(&o.v(), &v.v())
            .map_err(|e| self.failure(e))?;
        let setter = self
            .vm
            .op_write_elem(&o.v(), &key, v.v(), false)
            .map_err(|e| self.failure(e))?;
        self.write(o, setter, v)
    }

    /// Appends `val` to JS array `arr` in O(1) without interning `"length"` or invoking JS.
    ///
    /// - Fast path for writable, extensible, dense arrays: pushes directly onto the backing vector
    ///   with GC write barriers and circularity / heap-meter accounting, returning `Ok(true)`.
    /// - Sparse arrays fall back to `Array.prototype.push` sparse semantics (`Ok(true)`).
    /// - Frozen, sealed, non-extensible, circular, or max-length violations return the matching
    ///   JS `Error` as `Err(Val)`.
    /// - Non-arrays or doomed slots return `Ok(false)`.
    pub fn array_push(&mut self, arr: Val<'a>, val: Val<'a>) -> Result<bool, Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        let arr = Val::of(self.plain(arr));
        let Value::Obj(id) = arr.v() else {
            return Ok(false);
        };
        if (id as usize) >= self.vm.heap.len()
            || self.vm.gc_is_doomed(arr.v())
            || self.vm.gc_is_doomed(val.v())
        {
            return Ok(false);
        }
        let (is_array, flags) = {
            let o = &self.vm.heap[id as usize];
            (matches!(o.kind, Kind::Array(_)), o.flags)
        };
        if !is_array {
            return Ok(false);
        }
        if flags
            & (crate::object::FROZEN
                | crate::object::SEALED
                | crate::object::NON_EXTENSIBLE
                | crate::object::SPARSE)
            != 0
        {
            let prev_fault = self.vm.reads.fault.take();
            let res = crate::builtins::array::push_slow(self.vm, id, val.v());
            let res = self.vm.checked_native(res);
            self.vm.reads.fault = prev_fault;
            res.map_err(|e| self.failure(e))?;
            return Ok(true);
        }
        if val.v().may_hold_obj() {
            self.vm
                .reject_circular(id, &val.v(), "Array.push result")
                .map_err(|e| self.failure(e))?;
        }
        if let Kind::Array(items) = &self.vm.heap[id as usize].kind
            && items.len() >= self.vm.gc.max_array_len as usize
        {
            return Err(Val::of(self.vm.range_error("Invalid array length.")));
        }
        if self.vm.heap_meter.is_some() {
            self.vm.charge_elements(1);
        }
        if self.vm.heap.marking {
            self.vm.gc_shade_value(val.v());
        }
        self.vm.heap.mark_contained(val.v());
        // Indexing `&mut self.vm.heap[id as usize]` runs the SATB write barrier while marking.
        if let Kind::Array(items) = &mut self.vm.heap[id as usize].kind {
            items.push(Slot::pack(val.v()));
        }
        Ok(true)
    }

    fn read(&mut self, o: Val<'a>, read: Read) -> Result<Val<'a>, Val<'a>> {
        match read {
            Read::Value(v) => Ok(Val::of(v)),
            Read::Getter(g) => self.call(Val::of(g), o, &[]),
        }
    }

    fn write(&mut self, o: Val<'a>, setter: Option<Value>, v: Val<'a>) -> Result<(), Val<'a>> {
        match setter {
            Some(s) => self.call(Val::of(s), o, &[v]).map(|_| ()),
            None => Ok(()),
        }
    }

    /// `Object.keys(o)`: its own enumerable string keys, in order.
    pub fn keys(&mut self, o: Val<'a>) -> Vec<Val<'a>> {
        let Value::Obj(id) = self.plain(o) else {
            return Vec::new();
        };
        let keys = match self.vm.own_keys(id) {
            Ok(keys) => keys,
            Err(_) => return Vec::new(),
        };
        keys.into_iter()
            .map(|k| Val::of(self.vm.atom_val(k)))
            .collect()
    }

    /// Lets the next [`call`](Self::call) from here collect garbage while it runs, in the loops of the function called:
    /// one that runs long keeps no more than it needs. The caller must not use a [`Val`] it had before the call
    /// afterwards, not even one it passed: only the result is alive. Does nothing within another entry, whose values
    /// nothing holds.
    #[inline]
    pub fn collect_in_next_call(&mut self) {
        self.collect = self.outermost;
    }

    /// Calls a program function, as the program would call it. The time it takes is the program's.
    pub fn call(
        &mut self,
        f: Val<'a>,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> Result<Val<'a>, Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        let f = Val::of(self.plain(f));
        let collects = std::mem::take(&mut self.collect);
        // Only a closure's own frames start the run: a host function would hand the permission to what it calls.
        self.vm.collects_run = collects
            && matches!(f.v(), Value::Obj(id) if matches!(self.vm.heap[id as usize].kind, Kind::Closure(_)));
        let r = if args.is_empty() {
            self.vm.end_host_span(self.span.take());
            self.vm.call(&f.v(), this.v(), &[])
        } else if args.len() <= 8 {
            let mut stack_args = [Value::Undef; 8];
            for (dst, src) in stack_args.iter_mut().zip(args.iter()) {
                *dst = src.v();
            }
            self.vm.end_host_span(self.span.take());
            self.vm.call(&f.v(), this.v(), &stack_args[..args.len()])
        } else {
            let heap_args: Vec<Value> = args.iter().map(|v| v.v()).collect();
            self.vm.end_host_span(self.span.take());
            self.vm.call(&f.v(), this.v(), &heap_args)
        };
        if collects {
            self.vm.collects_run = false;
            self.atom_cache = [EMPTY_ATOM_SLOT; 8];
        }
        self.span = self.vm.host_span();
        r.map(Val::of).map_err(|e| self.failure(e))
    }

    /// Merges a precompiled [`CompiledModule`] into this live VM and executes it synchronously
    /// without re-compiling (ideal for host-implemented `require()` loaders). The time the module
    /// executes is counted as program time. Loaded modules survive snapshots and session save/restore.
    ///
    /// Each call appends and executes the module's bytecode, so embedder module loaders should
    /// cache module exports per specifier rather than repeatedly re-evaluating the same module.
    pub fn eval_compiled(&mut self, module: &CompiledModule) -> Result<Val<'a>, Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        let entry_idx = self.vm.load_module(module).map_err(|e| self.failure(e))?;
        let entry = make_module_entry(self.vm, entry_idx);
        self.call(Val::of(entry), Val::undefined(), &[])
    }

    /// Compiles `source` as a synchronous named module (respecting
    /// [`Limits::max_source_bytes`](crate::Limits::max_source_bytes)) and executes it in this live
    /// VM.
    pub fn eval_module(&mut self, source: &str, name: &str) -> Result<Val<'a>, Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        let limit = self.vm.limits.source_limit();
        let budget = self.vm.stack_remaining();
        let compiled =
            crate::run::compile_module_with_budget(source, name, false, 0, None, limit, budget);
        let compiled = match compiled {
            Ok(c) => c,
            Err(e) => {
                let msg = e
                    .message
                    .strip_prefix("SyntaxError: ")
                    .unwrap_or(&e.message);
                let err = match e.kind {
                    crate::DiagnosticKind::ParseError => self.vm.syntax_error(msg),
                    _ => {
                        let proto = self.vm.realm.error_proto;
                        self.vm.make_error(proto, msg)
                    }
                };
                return Err(Val::of(err));
            }
        };
        self.eval_compiled(&compiled)
    }

    /// Whether `v` is an object frozen via `Object.freeze`. O(1) `FROZEN` flag check; returns
    /// `false` for primitives, doomed/freed slots, and objects made non-extensible without
    /// `Object.freeze`.
    pub fn is_frozen(&self, v: Val<'a>) -> bool {
        let v = Val::of(self.plain(v));
        matches!(
            v.v(),
            Value::Obj(id)
                if (id as usize) < self.vm.heap.len()
                    && !self.vm.gc_is_doomed(v.v())
                    && self.vm.heap[id as usize].flags & crate::object::FROZEN != 0
        )
    }

    /// Freezes a plain object, array, or other freezable heap object in place (`FROZEN | SEALED |
    /// NON_EXTENSIBLE`). Returns `false` for primitives, doomed/freed slots, namespaces, non-empty
    /// typed arrays, or fatal VMs without mutating flags.
    pub fn freeze(&mut self, v: Val<'a>) -> bool {
        if self.vm.fatal.is_some() {
            return false;
        }
        let v = Val::of(self.plain(v));
        let Value::Obj(id) = v.v() else {
            return false;
        };
        if (id as usize) >= self.vm.heap.len() || self.vm.gc_is_doomed(v.v()) {
            return false;
        }
        if self.vm.is_namespace(id) {
            return false;
        }
        if let Kind::Bytes(b) = &self.vm.heap[id as usize].kind
            && b.elem.has_elements()
            && b.len > 0
        {
            return false;
        }
        crate::builtins::object::freeze_object(self.vm, id);
        true
    }

    /// A unique, ABA-safe numeric identity for a live heap object within this VM instance (valid
    /// across GC slot reuse), or `None` for primitives or doomed slots.
    ///
    /// Identities are scoped to the current VM instance and reset across
    /// [`Session::save`] / [`Runtime::restore_session`].
    pub fn object_id(&self, v: Val<'a>) -> Option<u64> {
        match self.plain(v) {
            Value::Obj(id) => self.vm.object_id(id),
            _ => None,
        }
    }

    /// Allocates a new `Uint8Array` populated directly from `bytes` without entering JS.
    pub fn new_bytes(&mut self, bytes: &[u8]) -> Val<'a> {
        if self.vm.realm.std.loaded & crate::builtins::LAZY_BYTES == 0 {
            self.vm.preserving_global_map(|vm| {
                crate::builtins::ensure(vm, crate::builtins::LAZY_BYTES);
            });
        }
        Val::of(crate::builtins::bytes::new_bytes(
            self.vm,
            bytes.to_vec(),
            false,
        ))
    }

    /// Reads global `name` directly from the VM's global table (lazily initializing built-in or
    /// host globals if needed without clobbering pre-existing custom globals). Returns
    /// `Ok(Val::undefined())` if no such global exists.
    pub fn get_global(&mut self, name: &str) -> Result<Val<'a>, Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        let key = self.key(name);
        if !crate::strings::has_mark(name) {
            if crate::builtins::has_unloaded_global(self.vm, name) {
                self.vm.preserving_global_map(|vm| {
                    crate::builtins::ensure_global(vm, name);
                });
            }
            let unmapped = !self.vm.global_map.contains_key(&key);
            let first_host_override =
                crate::host::has_host_global(self.vm, name) && !self.vm.is_global_resolved(key);
            if (unmapped || first_host_override)
                && crate::host::define_host_global_by_name(self.vm, name)
            {
                self.vm.mark_global_resolved(key);
            }
        }
        let val = self
            .vm
            .global_map
            .get(&key)
            .copied()
            .unwrap_or(Value::Undef);
        Ok(Val::of(val))
    }

    /// Sets global `name` to `v` in the VM's global table and updates any existing compiled global
    /// slots bound to `name`.
    pub fn set_global(&mut self, name: &str, v: Val<'a>) -> Result<(), Val<'a>> {
        if self.vm.fatal.is_some() {
            return Err(Val::undefined());
        }
        if self.vm.gc_is_doomed(v.v()) {
            return Ok(());
        }
        if !crate::strings::has_mark(name) && crate::builtins::has_unloaded_global(self.vm, name) {
            self.vm.preserving_global_map(|vm| {
                crate::builtins::ensure_global(vm, name);
            });
        }
        let key = self.key(name);
        self.vm.gc_shade_atom(key);
        if self.vm.heap.marking {
            self.vm.gc_shade_value(v.v());
        }
        self.vm.global_map.insert(key, v.v());
        self.vm.mark_global_resolved(key);
        for (i, &gname) in self.vm.global_names.iter().enumerate() {
            if gname == key {
                self.vm.globals[i] = v.v();
            }
        }
        Ok(())
    }

    /// The own members of a labeled object, each with its labels (`for_each_own`).
    #[cfg(feature = "labels")]
    fn labeled_own<const ALL: bool>(
        &mut self,
        o: Val<'a>,
    ) -> Result<Vec<(String, Val<'a>)>, Val<'a>> {
        let (inner, set) = self.vm.unlabel(&o.v());
        let mut own = Vec::new();
        self.visit_own::<ALL>(Val::of(inner), |key, v| {
            own.push((key.to_owned(), v));
            Ok(())
        })?;
        Ok(own
            .into_iter()
            .map(|(key, v)| (key, Val::of(self.vm.relabel(v.v(), set))))
            .collect())
    }

    /// Visit own string fields in storage order, without running script. Discard
    /// the result on None (a non-record, accessor, or unsupported field).
    pub fn record_fields(
        &self,
        record: Val<'a>,
        mut visit: impl FnMut(&str, Val<'a>) -> Option<()>,
    ) -> Option<()> {
        let Value::Obj(id) = record.v() else { return None };
        let obj = &self.vm.heap[id as usize];
        if !matches!(obj.kind, Kind::Ordinary) {
            return None;
        }
        let atoms = &self.vm.atoms;
        for prop in obj.props.iter(&self.vm.shapes) {
            if atoms.is_symbol(prop.key) {
                continue;
            }
            if prop.flags & (crate::object::ACCESSOR | crate::object::PENDING_STACK) != 0
                || prop.slot().is_uninit()
            {
                return None;
            }
            let name = self.text(Val::of(Value::Str(atoms.atom_str(prop.key))))?;
            visit(&name, Val::of(prop.value()))?;
        }
        Some(())
    }

    /// Counts writes to objects from now on, or no longer: until it was told to stop as often as to start. For a host
    /// that keeps something it worked out from objects while script may run.
    pub fn watch_writes(&mut self, on: bool) {
        self.vm.heap.watch(on)
    }

    /// How many were counted. New objects are written to too.
    pub fn writes_seen(&self) -> u64 {
        self.vm.heap.writes
    }

    /// Compare the primitive fields of two records sharing a data-only shape.
    /// Stop at the first nested value, whose comparison may run user code.
    pub fn same_record(&self, a: Val<'a>, b: Val<'a>) -> Option<bool> {
        let (Value::Obj(a), Value::Obj(b)) = (a.v(), b.v()) else {
            return None;
        };
        let (a, b) = (&self.vm.heap[a as usize], &self.vm.heap[b as usize]);
        if !matches!(a.kind, Kind::Ordinary) || !matches!(b.kind, Kind::Ordinary) {
            return None;
        }
        let (shape, left) = shaped_slice(&a.props)?;
        let (other, right) = shaped_slice(&b.props)?;
        if shape != other || shape.is_empty() {
            return None;
        }
        for (i, &(key, ())) in self.vm.shapes.get(shape).keys.iter().enumerate() {
            if self.vm.atoms.is_symbol(key) {
                continue;
            }
            let same = match (left[i].get(), right[i].get()) {
                (Value::Num(x), Value::Num(y)) => x == y,
                (Value::Bool(x), Value::Bool(y)) => x == y,
                (Value::Null, Value::Null) | (Value::Undef, Value::Undef) => true,
                (Value::Str(x), Value::Str(y)) => {
                    x == y
                        || self.text(Val::of(Value::Str(x)))?
                            == self.text(Val::of(Value::Str(y)))?
                }
                _ => return None,
            };
            if !same {
                return Some(false);
            }
        }
        Some(true)
    }

    /// Visit enumerable own string properties in JavaScript key order.
    pub fn for_each_own(
        &mut self,
        o: Val<'a>,
        f: impl FnMut(&str, Val<'a>) -> Result<(), Val<'a>>,
    ) -> Result<(), Val<'a>> {
        self.visit_own::<false>(o, f)
    }

    /// Like `for_each_own`, including non-enumerable properties such as array length.
    /// A throwing property reads as undefined so later fields can still be compared.
    pub fn for_each_own_string(
        &mut self,
        o: Val<'a>,
        f: impl FnMut(&str, Val<'a>) -> Result<(), Val<'a>>,
    ) -> Result<(), Val<'a>> {
        self.visit_own::<true>(o, f)
    }

    fn visit_own<const ALL: bool>(
        &mut self,
        o: Val<'a>,
        mut f: impl FnMut(&str, Val<'a>) -> Result<(), Val<'a>>,
    ) -> Result<(), Val<'a>> {
        // The members of a labeled object carry its labels, as `get` reads them.
        #[cfg(feature = "labels")]
        if let Value::Lbl(_) = o.v() {
            for (key, v) in self.labeled_own::<ALL>(o)? {
                f(&key, v)?;
            }
            return Ok(());
        }
        let Value::Obj(id) = o.v() else {
            return Ok(());
        };
        let obj = &self.vm.heap[id as usize];
        if matches!(obj.kind, Kind::Ordinary | Kind::Error(_)) {
            if let Some((shape, values)) = shaped_slice(&obj.props) {
                if for_each_own_shaped::<ALL>(
                    shape,
                    values,
                    &self.vm.shapes,
                    &self.vm.atoms,
                    &mut f,
                )? {
                    return Ok(());
                }
            } else {
                match &obj.props {
                    crate::object::Props::Empty => return Ok(()),
                    crate::object::Props::Inline1 { value, key, flags } => {
                        if (!ALL && *flags & crate::object::ENUMERABLE == 0)
                            || self.vm.atoms.is_symbol(*key)
                        {
                            return Ok(());
                        }
                        if *flags & (crate::object::ACCESSOR | crate::object::PENDING_STACK) == 0
                            && !value.is_uninit()
                        {
                            return emit_own_key(
                                &self.vm.atoms,
                                *key,
                                Val::of(value.get()),
                                &mut f,
                            );
                        }
                    }
                    _ => {
                        let fast = obj.props.iter(&self.vm.shapes).all(|p| {
                            (!ALL && p.flags & crate::object::ENUMERABLE == 0)
                                || self.vm.atoms.is_symbol(p.key)
                                || (p.flags
                                    & (crate::object::ACCESSOR | crate::object::PENDING_STACK)
                                    == 0
                                    && !p.slot().is_uninit()
                                    && self.vm.atoms.index(p.key).is_none())
                        });
                        if fast {
                            for p in obj.props.iter(&self.vm.shapes) {
                                if (!ALL && p.flags & crate::object::ENUMERABLE == 0)
                                    || self.vm.atoms.is_symbol(p.key)
                                {
                                    continue;
                                }
                                emit_own_key(&self.vm.atoms, p.key, Val::of(p.value()), &mut f)?;
                            }
                            return Ok(());
                        }
                    }
                }
            }
        }
        let virtual_keys = self.vm.is_namespace(id) || matches!(obj.kind, Kind::HostObject(_));
        let keys = if ALL {
            self.vm.own_property_keys(id)
        } else {
            self.vm.own_keys(id)
        }
        .map_err(|e| self.failure(e))?;
        for key in keys {
            if (ALL && self.vm.atoms.is_symbol(key))
                || (!ALL
                    && !virtual_keys
                    && !self.vm.own_slot(id, key).is_some_and(|s| s.enumerable))
            {
                continue;
            }
            let value = self
                .vm
                .op_read(&o.v(), key)
                .map_err(|e| self.failure(e))
                .and_then(|read| self.read(o, read));
            let val = match value {
                Err(_) if ALL && !self.is_fatal() => Val::undefined(),
                result => result?,
            };
            emit_own_key(&self.vm.atoms, key, val, &mut f)?;
        }
        Ok(())
    }

    /// Whether the VM has terminated with a fatal error (such as timeout or memory limit),
    /// distinguishing fatal termination from a normal JavaScript `throw undefined`.
    pub fn is_fatal(&self) -> bool {
        self.vm.fatal.is_some()
    }

    /// Formats `v` into a human-readable string without invoking any JavaScript code or mutating
    /// the VM. Safe on circular objects and deeply nested structures.
    pub fn format_val(&self, v: Val<'a>) -> String {
        format_val_readonly(self.vm, v.v())
    }

    /// A new `Error`, to throw: the function's `Err`.
    pub fn error(&mut self, message: &str) -> Val<'a> {
        let proto = self.vm.realm.error_proto;
        let message = crate::strings::external_text(message.to_owned());
        Val::of(self.vm.make_error(proto, &message))
    }

    /// A new `TypeError`, to throw.
    pub fn type_error(&mut self, message: &str) -> Val<'a> {
        let message = crate::strings::external_text(message.to_owned());
        Val::of(self.vm.type_error(&message))
    }
}

/// Safe, non-JS-invoking human-readable formatting for [`HostCtx::format_val`] and
/// [`LiveSession::take_unhandled_rejections`](crate::LiveSession::take_unhandled_rejections).
pub(crate) fn format_val_readonly(vm: &Vm, v: Value) -> String {
    match v {
        #[cfg(feature = "labels")]
        Value::Lbl(id) => format_val_readonly(vm, vm.lbl(id).0),
        Value::Undef | Value::Uninit => "undefined".to_owned(),
        Value::Null => "null".to_owned(),
        Value::Bool(b) => (if b { "true" } else { "false" }).to_owned(),
        Value::Num(n) => crate::value::num_to_string(n),
        Value::Str(s) => {
            let text = crate::strings::host_text(vm.text(s));
            let mut out = String::new();
            push_bounded(&mut out, &text, FORMAT_MAX_LEN);
            out
        }
        Value::Sym(s) => {
            let mut out = String::new();
            push_bounded(&mut out, &symbol_text(vm, s), FORMAT_MAX_LEN);
            out
        }
        Value::Token(_) => "{}".to_owned(),
        Value::Big(id) => {
            let mut out = String::new();
            push_bounded(&mut out, &vm.big_text(id), FORMAT_MAX_LEN);
            if out.len() < FORMAT_MAX_LEN {
                out.push('n');
            }
            out
        }
        Value::Obj(_) => {
            let mut out = String::new();
            let mut seen = Vec::new();
            format_readonly_inner(vm, v, &mut out, &mut seen, 0, FORMAT_MAX_LEN);
            out
        }
    }
}

const FORMAT_MAX_DEPTH: usize = 16;
const FORMAT_MAX_LEN: usize = 4096;

/// Appends `s` to `out` up to `max_len` bytes, appending `"..."` if truncated.
fn push_bounded(out: &mut String, s: &str, max_len: usize) {
    if out.len() >= max_len {
        return;
    }
    let avail = max_len - out.len();
    if s.len() <= avail {
        out.push_str(s);
        return;
    }
    let mut cut = avail;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    out.push_str(&s[..cut]);
    out.push_str("...");
}

fn symbol_text(vm: &Vm, s: crate::object::Atom) -> Cow<'_, str> {
    crate::strings::host_text(vm.atoms.text(s))
}

fn format_readonly_inner(
    vm: &Vm,
    v: Value,
    out: &mut String,
    seen: &mut Vec<crate::value::Id>,
    depth: usize,
    max_len: usize,
) {
    if out.len() >= max_len {
        return;
    }
    match v {
        #[cfg(feature = "labels")]
        Value::Lbl(id) => format_readonly_inner(vm, vm.lbl(id).0, out, seen, depth, max_len),
        Value::Undef | Value::Uninit => out.push_str("undefined"),
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(&crate::value::num_to_string(n)),
        Value::Str(s) => {
            let text = crate::strings::host_text(vm.text(s));
            out.push('"');
            for ch in text.chars() {
                match ch {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c => out.push(c),
                }
                if out.len() >= max_len {
                    out.push_str("...\"");
                    return;
                }
            }
            out.push('"');
        }
        Value::Sym(s) => push_bounded(out, &symbol_text(vm, s), max_len),
        Value::Token(_) => out.push_str("{}"),
        Value::Big(id) => {
            push_bounded(out, &vm.big_text(id), max_len);
            if out.len() < max_len {
                out.push('n');
            }
        }
        Value::Obj(id) => {
            if depth >= FORMAT_MAX_DEPTH {
                out.push_str("...");
                return;
            }
            if seen.contains(&id) {
                out.push_str("[Circular]");
                return;
            }
            seen.push(id);
            let obj = &vm.heap[id as usize];
            match &obj.kind {
                Kind::Error(_) => {
                    let budget = max_len.saturating_sub(out.len());
                    let name = peek_str_prop(vm, id, vm.names.name, seen, depth + 1, budget)
                        .unwrap_or_else(|| "Error".to_owned());
                    let msg_budget = budget.saturating_sub(name.len());
                    let msg = peek_str_prop(vm, id, vm.names.message, seen, depth + 1, msg_budget)
                        .unwrap_or_default();
                    if msg.is_empty() {
                        push_bounded(out, &name, max_len);
                    } else if name.is_empty() {
                        push_bounded(out, &msg, max_len);
                    } else {
                        push_bounded(out, &name, max_len);
                        if out.len() < max_len {
                            out.push_str(": ");
                            push_bounded(out, &msg, max_len);
                        }
                    }
                }
                Kind::Array(items) => {
                    out.push('[');
                    for (i, &item) in items.iter().enumerate() {
                        if i > 0 {
                            out.push_str(", ");
                        }
                        if out.len() >= max_len {
                            out.push_str("...");
                            break;
                        }
                        if !item.is_uninit() {
                            format_readonly_inner(vm, item.get(), out, seen, depth + 1, max_len);
                        }
                    }
                    if obj.flags & crate::object::SPARSE != 0 {
                        if !items.is_empty() {
                            out.push_str(", ");
                        }
                        out.push_str("...");
                    }
                    out.push(']');
                }
                Kind::Closure(c) => {
                    let n = crate::strings::host_text(vm.atoms.text(c.proto.name));
                    if n.is_empty() {
                        out.push_str("[Function (anonymous)]");
                    } else {
                        out.push_str("[Function: ");
                        push_bounded(out, &n, max_len);
                        out.push(']');
                    }
                }
                Kind::Native { name, .. } => {
                    let n = crate::strings::host_text(vm.atoms.text(*name));
                    if n.is_empty() {
                        out.push_str("[Function (anonymous)]");
                    } else {
                        out.push_str("[Function: ");
                        push_bounded(out, &n, max_len);
                        out.push(']');
                    }
                }
                Kind::Bound(_) => out.push_str("[Function (bound)]"),
                Kind::Promise(_) => out.push_str("[Promise]"),
                Kind::Bytes(b) => {
                    out.push_str(b.elem.name());
                    out.push('(');
                    out.push_str(&b.len.to_string());
                    out.push(')');
                }
                Kind::Date(ms) => {
                    if ms.is_nan() {
                        out.push_str("Invalid Date");
                    } else {
                        out.push_str("Date(");
                        out.push_str(&crate::value::num_to_string(*ms));
                        out.push(')');
                    }
                }
                Kind::RegExp(r) => {
                    out.push('/');
                    push_bounded(out, &crate::strings::host_text(r.source()), max_len);
                    if out.len() < max_len {
                        out.push('/');
                        push_bounded(out, &crate::strings::host_text(r.flags()), max_len);
                    }
                }
                Kind::Map(m) => {
                    out.push_str("Map(");
                    out.push_str(&m.live.to_string());
                    out.push(')');
                }
                Kind::Set(m) => {
                    out.push_str("Set(");
                    out.push_str(&m.live.to_string());
                    out.push(')');
                }
                Kind::WeakMap(_) => out.push_str("WeakMap { <items unknown> }"),
                Kind::WeakSet(_) => out.push_str("WeakSet { <items unknown> }"),
                Kind::Ordinary | Kind::HostItems(_) | Kind::Arguments(_) => {
                    out.push('{');
                    let mut first = true;
                    for p in obj.props.iter(&vm.shapes) {
                        if p.flags & crate::object::ENUMERABLE == 0 || vm.atoms.is_symbol(p.key) {
                            continue;
                        }
                        if out.len() >= max_len {
                            out.push_str(", ...");
                            break;
                        }
                        if first {
                            out.push(' ');
                            first = false;
                        } else {
                            out.push_str(", ");
                        }
                        push_bounded(
                            out,
                            &crate::strings::host_text(vm.atoms.text(p.key)),
                            max_len,
                        );
                        if out.len() >= max_len {
                            break;
                        }
                        out.push_str(": ");
                        if p.flags & crate::object::ACCESSOR != 0 {
                            out.push_str("[Getter]");
                        } else {
                            format_readonly_inner(vm, p.value(), out, seen, depth + 1, max_len);
                        }
                    }
                    if !first {
                        out.push(' ');
                    }
                    out.push('}');
                }
                _ => out.push_str("[Object]"),
            }
            seen.pop();
        }
    }
}

/// Walks `id`'s prototype chain without invoking getters to read a plain string property, threading
/// `seen`, `depth`, and `max_len` so cyclic `Error` prototypes cannot overflow the stack.
fn peek_str_prop(
    vm: &Vm,
    mut id: crate::value::Id,
    key: crate::strings::Atom,
    seen: &mut Vec<crate::value::Id>,
    depth: usize,
    max_len: usize,
) -> Option<String> {
    for _ in 0..64 {
        let obj = &vm.heap[id as usize];
        if let Some(p) = obj.props.prop(key, &vm.shapes) {
            if p.flags & crate::object::ACCESSOR != 0 {
                return None;
            }
            return match p.value() {
                Value::Str(s) => {
                    let mut buf = String::new();
                    push_bounded(&mut buf, &crate::strings::host_text(vm.text(s)), max_len);
                    Some(buf)
                }
                Value::Undef | Value::Uninit => None,
                other => {
                    let mut buf = String::new();
                    format_readonly_inner(vm, other, &mut buf, seen, depth, max_len);
                    Some(buf)
                }
            };
        }
        id = obj.proto()?;
    }
    None
}

const _: () = {
    const fn owned<T: Send + 'static>() {}
    owned::<Session>();
};

#[cfg(all(test, feature = "compiler"))]
mod tests {
    use super::*;

    #[test]
    fn host_ctx_get_missing_key_does_not_intern_atom() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                let obj = ctx
                    .eval_module("return { a: 1, b: 'ok' };", "obj.js")
                    .unwrap();
                let null_proto = ctx
                    .eval_module(
                        "const o = Object.create(null); o.x = 7; return o;",
                        "null_proto.js",
                    )
                    .unwrap();
                let with_getter = ctx
                    .eval_module("return { get x() { return 42; } };", "getter.js")
                    .unwrap();

                let atoms_before = ctx.vm().atoms.atoms_len();
                for missing in [
                    "never_interned_optional_prop_1",
                    "never_interned_tooltip_prop_2",
                    "never_interned_aria_label_3",
                ] {
                    assert!(ctx.get_data(obj, missing).unwrap().is_undefined());
                    assert!(ctx.get(obj, missing).unwrap().is_undefined());
                    assert!(ctx.get(null_proto, missing).unwrap().is_undefined());
                }
                assert_eq!(
                    ctx.vm().atoms.atoms_len(),
                    atoms_before,
                    "HostCtx::get for missing keys on ordinary objects must not intern new atoms"
                );

                // Own data properties, inherited Object.prototype methods, and getters stay exact.
                assert_eq!(ctx.get(obj, "a").unwrap().as_f64(), Some(1.0));
                let b_val = ctx.get(obj, "b").unwrap();
                assert_eq!(ctx.text(b_val).as_deref(), Some("ok"));
                assert_eq!(ctx.get(null_proto, "x").unwrap().as_f64(), Some(7.0));
                assert!(ctx.get(null_proto, "toString").unwrap().is_undefined());
                let to_str = ctx.get(obj, "toString").unwrap();
                assert_eq!(ctx.type_of(to_str), "function");
                assert_eq!(ctx.get(with_getter, "x").unwrap().as_f64(), Some(42.0));

                // HostItems must still invoke its host getter even for never-interned keys.
                let hi_get = ctx
                    .eval_module("return (k) => 'hi:' + k;", "hi_get.js")
                    .unwrap();
                let hi = ctx
                    .host_items(Val::null(), hi_get, Val::undefined())
                    .unwrap();
                let hi_val = ctx.get(hi, "never_interned_host_item_key").unwrap();
                assert_eq!(
                    ctx.text(hi_val).as_deref(),
                    Some("hi:never_interned_host_item_key")
                );
            })
            .unwrap();
    }

    #[test]
    fn host_ctx_get_zero_intern_on_fresh_vm_and_mutated_object_proto() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                // Fresh VM before any built-in mutation holds `Object.prototype` in `Base::Shared`.
                assert!(ctx.vm().heap.is_base_shared());
                let obj = ctx.object();
                let atoms_before = ctx.vm().atoms.atoms_len();
                for missing in [
                    "fresh_vm_missing_prop_1",
                    "fresh_vm_missing_prop_2",
                    "fresh_vm_missing_prop_3",
                ] {
                    assert!(ctx.get(obj, missing).unwrap().is_undefined());
                }
                assert_eq!(
                    ctx.vm().atoms.atoms_len(),
                    atoms_before,
                    "HostCtx::get must stay zero-intern on a pristine Base::Shared Object.prototype"
                );

                // Mutating Object.prototype (data + getter) must remain immediately observable.
                ctx.eval_module(
                    r#"
                    Object.prototype.injected_proto_prop = 99;
                    Object.defineProperty(Object.prototype, "injected_proto_getter", {
                        get() { return 123; },
                        configurable: true,
                    });
                    return undefined;
                    "#,
                    "mutate_object_proto.js",
                )
                .unwrap();
                assert!(ctx.get_data(obj, "injected_proto_prop").is_none());
                assert!(ctx.get_data(obj, "injected_proto_getter").is_none());
                assert_eq!(
                    ctx.get(obj, "injected_proto_prop").unwrap().as_f64(),
                    Some(99.0)
                );
                assert_eq!(
                    ctx.get(obj, "injected_proto_getter").unwrap().as_f64(),
                    Some(123.0)
                );
                assert!(
                    ctx.get(obj, "still_missing_after_proto_mutation")
                        .unwrap()
                        .is_undefined()
                );
            })
            .unwrap();
    }

    #[test]
    fn dates_are_read_and_changed_with_the_methods_they_come_with() {
        let rt = Runtime::make();
        let shared = rt.live_session("return undefined;", &ProgramOptions::new()).unwrap().shared();
        let handle = shared.handle();
        let field = |ms: f64, name: &str| handle.look(|js| js.date_field(ms, name)).unwrap();
        let run = |code: &str| shared.with(|ctx| ctx.eval_module(code, "part.js").map(drop).unwrap()).unwrap();
        run("new WeakMap(); new Date();");
        let same = |a, b| handle.look(|js| js.same_calendar_day(a, b)).unwrap();
        assert_eq!(same(0., 0.), Some(true));
        assert_eq!(same(-172_800_000., 0.), Some(false));
        assert_eq!(same(f64::NAN, f64::NAN), Some(false));
        assert_eq!(same(9e15, 9e15), Some(false));
        assert_eq!(field(0., "getUTCFullYear"), Some(1970.));
        assert_eq!(field(-1., "getUTCDate"), Some(31.));
        assert_eq!(field(7., "getTime"), Some(7.));
        assert!(field(f64::NAN, "getMonth").unwrap().is_nan());
        assert_eq!(field(0., "setTime"), None);
        shared
            .with(|ctx| {
                let date = ctx.date(0.);
                assert_eq!(ctx.change_date(date, "setUTCDate", &[3., 9.]), Some(172_800_000.));
                assert_eq!(ctx.date_ms(date), Some(172_800_000.));
                assert!(ctx.change_date(date, "setTime", &[f64::NAN]).unwrap().is_nan());
                assert_eq!(ctx.change_date(date, "setUTCDate", &[3.]), None);
                assert_eq!(ctx.change_date(date, "getTime", &[]), None);

                let owners = ctx.eval_module("return new WeakMap();", "owners.js").unwrap();
                let owners = ctx.pin(owners).unwrap();
                ctx.own_dates(&owners);
                let told = std::rc::Rc::new(std::cell::Cell::new(0.));
                let tell = told.clone();
                let owner = ctx
                    .local_fn("told", move |_, args| {
                        tell.set(args.get(0).as_f64().unwrap());
                        Ok(Val::undefined())
                    })
                    .unwrap();
                let owned = ctx.owned_date(5., owner);
                assert_eq!(ctx.change_date(owned, "setTime", &[6.]), None);
                let six = ctx.get(owned, "setTime").unwrap();
                assert_eq!(ctx.call(six, owned, &[Val::num(6.)]).unwrap().as_f64(), Some(6.));
                assert_eq!((told.get(), ctx.date_ms(owned)), (6., Some(6.)));
            })
            .unwrap();
        run("Date.prototype.getFullYear = Date.prototype.getMonth; Date.prototype.setUTCDate = () => 1;");
        assert_eq!(field(0., "getFullYear"), None);
        assert_eq!(same(0., 0.), None);
        assert_eq!(field(0., "getUTCFullYear"), Some(1970.));
        shared
            .with(|ctx| {
                let date = ctx.date(0.);
                assert_eq!(ctx.change_date(date, "setUTCDate", &[3.]), None);
            })
            .unwrap();
    }

    #[test]
    fn a_look_sees_what_an_entry_reads() {
        let rt = Runtime::make();
        let shared = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap()
            .shared();
        let handle = shared.handle();
        let (o, list, class) = handle
            .with(|ctx| {
                let o = ctx
                    .eval_module(
                        r#"const o = {n: 1.5, t: "text", e: "\u00e9", b: false, z: null, u: undefined, o: {}, stack: 1};
                        Object.defineProperty(o, "g", { get() { throw 1; } });
                        o.list = [7, , "x", {}];
                        o.list.extra = 1;
                        o.own = Object.create({n: 1});
                        return o;"#,
                        "look.js",
                    )
                    .unwrap();
                let (list, own) = (ctx.get(o, "list").unwrap(), ctx.get(o, "own").unwrap());
                (ctx.pin(o).unwrap(), ctx.pin(list).unwrap(), ctx.pin(own).unwrap())
            })
            .unwrap();
        let check = || {
            let data = |name: &str| handle.look(|l| l.data(o.root(), name).map(|s| format!("{s:?}"))).unwrap();
            for (name, seen) in [
                ("n", "Number(1.5)"),
                ("t", "Text(\"text\")"),
                ("e", "Text(\"\u{e9}\")"),
                ("b", "Bool(false)"),
                ("z", "Null"),
                ("u", "Undefined"),
                ("nowhere", "Undefined"),
                ("o", "Object"),
            ] {
                assert_eq!(data(name).as_deref(), Some(seen), "{name}");
            }
            for name in ["g", "stack", "toString"] {
                assert_eq!(data(name), None, "{name}");
            }
            handle
                .look(|l| {
                    assert_eq!(l.data(class.root(), "n"), None);
                    assert_eq!(l.data(list.root(), "length"), Some(Seen::Number(4.)));
                    assert_eq!(l.data(list.root(), "extra"), None);
                    assert_eq!(l.array_item(list.root(), 0), Some(Seen::Number(7.)));
                    assert_eq!(l.array_item(list.root(), 1), None);
                    assert_eq!(l.array_item(list.root(), 3), Some(Seen::Object));
                    assert_eq!(l.array_item(list.root(), 4), None);
                    assert_eq!(l.array_item(o.root(), 0), None);
                    assert!(l.original_string_method("replace"));
                })
                .unwrap();
        };
        check();
        // The same from code a hook called, which lends its session.
        handle.with(|ctx| ctx.with_reentry(check)).unwrap();
        // One in use can't be looked at.
        handle.with(|_| assert!(handle.look(|_| ()).is_none())).unwrap();

        let again = |text: &str| handle.look(|l| l.replace_text(text, "[?#].*$", "", "")).unwrap();
        assert_eq!(again("a?b"), None, "not compiled yet");
        handle.with(|ctx| ctx.replace_text("a?b", "[?#].*$", "", "")).unwrap();
        assert_eq!(again("a?b"), Some(Some("a".into())));
        assert_eq!(again("ab"), Some(None));
        handle
            .with(|ctx| {
                ctx.eval_module(
                    "Object.prototype.nowhere = 3; String.prototype.replace = () => 1; return 1;",
                    "other.js",
                )
                .map(|_| ())
                .unwrap();
            })
            .unwrap();
        assert!(handle.look(|l| l.data(o.root(), "nowhere").is_none()).unwrap());
        assert_eq!(again("a?b"), None);
    }

    #[test]
    fn host_ctx_string_method_checks_each_property_without_calling_it() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                assert!(ctx.original_string_method("charAt"));
                assert!(ctx.original_string_method("toUpperCase"));
                assert!(ctx.original_string_method("toLowerCase"));
                assert!(!ctx.original_string_method("other"));
                let seen = ctx
                    .eval_module(
                        r#"const seen = {hits: 0};
                        const p = String.prototype;
                        p.toLowerCase = p.toUpperCase;
                        Object.defineProperty(p, "charAt", { get() { ++seen.hits; return p.toUpperCase; } });
                        return seen;"#,
                        "methods.js",
                    )
                    .unwrap();
                assert!(!ctx.original_string_method("charAt"));
                assert!(!ctx.original_string_method("toLowerCase"));
                assert!(ctx.original_string_method("toUpperCase"));
                assert_eq!(ctx.get(seen, "hits").unwrap().as_f64(), Some(0.0));
            })
            .unwrap();
    }

    #[test]
    fn host_ctx_find_data_never_runs_script() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                let pair = ctx
                    .eval_module(
                        r#"const seen = {hits: 0};
                        return [seen, [{id: "x"}, { get id() { ++seen.hits; return "y"; } }]];"#,
                        "rows.js",
                    )
                    .unwrap();
                let seen = ctx.get_index(pair, 0).unwrap();
                let data = ctx.get_index(pair, 1).unwrap();
                let x = ctx.string("x");
                let y = ctx.string("y");
                assert!(ctx.find_data(data, "id", x).is_some());
                assert!(ctx.find_data(data, "id", y).is_none());
                assert_eq!(ctx.get(seen, "hits").unwrap().as_f64(), Some(0.0));
                let hole = ctx.eval_module("return [,];", "hole.js").unwrap();
                assert!(ctx.find_data(hole, "id", x).is_none());
                ctx.eval_module("Array.prototype.find = () => null;", "replace.js")
                    .unwrap();
                assert!(ctx.find_data(data, "id", x).is_none());
            })
            .unwrap();
    }

    #[test]
    fn host_ctx_index_fast_paths_array_and_bytes() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("return undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                let arr = ctx.eval_module("return [10, 20];", "arr.js").unwrap();
                assert_eq!(ctx.array_item(arr, 0).unwrap().as_f64(), Some(10.0));
                assert!(ctx.array_item(arr, 2).is_none());
                let hole = ctx.eval_module("return [, undefined];", "hole.js").unwrap();
                assert!(ctx.array_item(hole, 0).is_none());
                assert!(ctx.array_item(hole, 1).unwrap().is_undefined());
                assert_eq!(ctx.get_index(arr, 0).unwrap().as_f64(), Some(10.0));
                assert_eq!(ctx.get_index(arr, 1).unwrap().as_f64(), Some(20.0));
                assert!(ctx.get_index(arr, 2).unwrap().is_undefined());

                ctx.set_index(arr, 1, Val::num(25.0)).unwrap();
                ctx.set_index(arr, 2, Val::num(30.0)).unwrap();
                assert_eq!(ctx.array_len(arr), Some(3));
                assert_eq!(ctx.get_index(arr, 1).unwrap().as_f64(), Some(25.0));
                assert_eq!(ctx.get_index(arr, 2).unwrap().as_f64(), Some(30.0));

                let bytes = ctx.new_bytes(&[1, 2, 3]);
                assert_eq!(ctx.get_index(bytes, 1).unwrap().as_f64(), Some(2.0));
                assert!(ctx.get_index(bytes, 5).unwrap().is_undefined());
                ctx.set_index(bytes, 1, Val::num(99.0)).unwrap();
                ctx.set_index(bytes, 5, Val::num(77.0)).unwrap();
                assert_eq!(ctx.get_index(bytes, 1).unwrap().as_f64(), Some(99.0));
                assert!(ctx.get_index(bytes, 5).unwrap().is_undefined());
            })
            .unwrap();
    }

    #[test]
    fn host_ctx_set_proto_setter_readonly_frozen_and_gc_marking() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .unwrap();

        session
            .enter(|ctx| {
                let state = ctx
                    .eval_module(
                        r#"
                        let setterHits = 0;
                        let setterVal = 0;
                        Object.defineProperty(Object.prototype, "proto_setter", {
                            configurable: true,
                            set(v) { setterHits += 1; setterVal = v; },
                            get() { return setterVal; },
                        });
                        Object.defineProperty(Object.prototype, "proto_ro", {
                            configurable: true,
                            value: 10,
                            writable: false,
                        });
                        const plain = { a: 1 };
                        const jsProbe = {};
                        let jsRoResult;
                        try {
                            jsProbe.proto_ro = 20;
                            jsRoResult = jsProbe.proto_ro;
                        } catch (_) {
                            jsRoResult = -1;
                        }
                        const ownRo = {};
                        Object.defineProperty(ownRo, "k", { value: 5, writable: false });
                        const frozen = Object.freeze({ x: 1 });
                        return {
                            plain,
                            ownRo,
                            frozen,
                            jsRoResult,
                            hits: () => setterHits,
                        };
                        "#,
                        "set_edge.js",
                    )
                    .unwrap();

                let plain = ctx.get(state, "plain").unwrap();
                let own_ro = ctx.get(state, "ownRo").unwrap();
                let frozen = ctx.get(state, "frozen").unwrap();
                let js_ro_result = ctx.get(state, "jsRoResult").unwrap().as_f64().unwrap();
                let hits_fn = ctx.get(state, "hits").unwrap();

                ctx.set(plain, "a", Val::num(2.0)).unwrap();
                ctx.set(plain, "b", Val::num(3.0)).unwrap();
                assert_eq!(ctx.get(plain, "a").unwrap().as_f64(), Some(2.0));
                assert_eq!(ctx.get(plain, "b").unwrap().as_f64(), Some(3.0));

                // Inherited setter on Object.prototype must fire via the slow path.
                ctx.set(plain, "proto_setter", Val::num(77.0)).unwrap();
                assert_eq!(
                    ctx.call(hits_fn, Val::undefined(), &[]).unwrap().as_f64(),
                    Some(1.0)
                );
                assert_eq!(ctx.get(plain, "proto_setter").unwrap().as_f64(), Some(77.0));

                // Inherited read-only prop on Object.prototype falls back to slow path and matches JS.
                let host_ro_result = match ctx.set(plain, "proto_ro", Val::num(20.0)) {
                    Ok(()) => ctx.get(plain, "proto_ro").unwrap().as_f64().unwrap(),
                    Err(_) => -1.0,
                };
                assert_eq!(host_ro_result, js_ro_result);

                // Own read-only property and frozen object must reject writes.
                assert!(ctx.set(own_ro, "k", Val::num(9.0)).is_err());
                assert_eq!(ctx.get(own_ro, "k").unwrap().as_f64(), Some(5.0));
                assert!(ctx.set(frozen, "x", Val::num(9.0)).is_err());
                assert!(ctx.set(frozen, "y", Val::num(9.0)).is_err());
                assert_eq!(ctx.get(frozen, "x").unwrap().as_f64(), Some(1.0));
            })
            .unwrap();

        // Active GC marking SATB barrier: values & keys written via HostCtx::set while
        // `vm.heap.marking` is true must survive full GC collection intact.
        let holder_root = session
            .enter(|ctx| {
                let holder = ctx.object();
                ctx.set(holder, "existing", Val::num(1.0)).unwrap();
                ctx.root(holder).unwrap()
            })
            .unwrap();
        session.vm_mut().gc_start_for_test();
        assert!(session.vm().heap.marking);
        {
            let vm = session.vm_mut();
            let mut ctx = HostCtx::new(vm, None);
            let holder = ctx.get_root(holder_root).unwrap();
            let child = ctx.object();
            let payload = ctx.string("survived_marking_payload");
            ctx.set(child, "msg", payload).unwrap();
            ctx.set(holder, "existing", child).unwrap();
            ctx.set(holder, "fresh_marking_key", payload).unwrap();
        }
        session.collect_garbage();
        session
            .enter(|ctx| {
                let holder = ctx.get_root(holder_root).unwrap();
                let child = ctx.get(holder, "existing").unwrap();
                let msg = ctx.get(child, "msg").unwrap();
                assert_eq!(ctx.text(msg).as_deref(), Some("survived_marking_payload"));
                let direct = ctx.get(holder, "fresh_marking_key").unwrap();
                assert_eq!(
                    ctx.text(direct).as_deref(),
                    Some("survived_marking_payload")
                );
            })
            .unwrap();
        session.unroot(&[holder_root]);
    }

    #[test]
    fn host_ctx_atom_cache_survives_mid_ctx_gc_and_mark_collision() {
        // Verify last-byte mixing separates keys sharing first byte and length.
        assert_ne!(atom_cache_slot("foo_a"), atom_cache_slot("foo_b"));

        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .unwrap();
        let obj_root = session
            .enter(|ctx| {
                let obj = ctx.object();
                ctx.root(obj).unwrap()
            })
            .unwrap();

        let vm = session.vm_mut();
        let mut ctx = HostCtx::new(vm, None);

        // Warm atom_cache with a transient key on an unrooted object, collect it mid-HostCtx,
        // and verify subsequent get/set never return a freed/stale atom.
        let transient = ctx.object();
        ctx.set(transient, "temp_gc_key_alpha", Val::num(1.0))
            .unwrap();
        assert_eq!(
            ctx.get(transient, "temp_gc_key_alpha").unwrap().as_f64(),
            Some(1.0)
        );
        ctx.vm_mut().gc_collect_full();

        let obj = ctx.get_root(obj_root).unwrap();
        assert!(ctx.get(obj, "temp_gc_key_alpha").unwrap().is_undefined());
        ctx.set(obj, "temp_gc_key_alpha", Val::num(42.0)).unwrap();
        assert_eq!(
            ctx.get(obj, "temp_gc_key_alpha").unwrap().as_f64(),
            Some(42.0)
        );

        // Force a cache-slot collision between an ASCII key and a key containing `MARK`.
        let mark_key = format!("a{}z", crate::strings::MARK);
        let mark_slot = atom_cache_slot(&mark_key);
        let ascii_key = (b'a'..=b'z')
            .map(|c| format!("x{}", c as char))
            .find(|s| atom_cache_slot(s) == mark_slot)
            .expect("ASCII key colliding with mark_key slot");

        ctx.set(obj, &ascii_key, Val::num(7.0)).unwrap();
        ctx.set(obj, &mark_key, Val::num(11.0)).unwrap();
        assert_eq!(ctx.get(obj, &ascii_key).unwrap().as_f64(), Some(7.0));
        assert_eq!(ctx.get(obj, &mark_key).unwrap().as_f64(), Some(11.0));
        assert_eq!(ctx.get(obj, &ascii_key).unwrap().as_f64(), Some(7.0));

        session.unroot(&[obj_root]);
    }

    #[test]
    fn host_ctx_for_each_own_empty_inline1_shaped_mixed_and_non_ascii() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .unwrap();
        session
            .enter(|ctx| {
                fn collect_own<'a>(ctx: &mut HostCtx<'a>, obj: Val<'a>) -> Vec<(String, f64)> {
                    let mut out = Vec::new();
                    ctx.for_each_own(obj, |k, v| {
                        out.push((k.to_owned(), v.as_f64().unwrap()));
                        Ok(())
                    })
                    .unwrap();
                    out
                }

                // Empty
                let empty = ctx.object();
                assert!(collect_own(ctx, empty).is_empty());

                // Inline1 (enumerable + non-enumerable)
                let inline1 = ctx.object();
                ctx.set(inline1, "only", Val::num(1.0)).unwrap();
                assert_eq!(collect_own(ctx, inline1), vec![("only".to_owned(), 1.0)]);

                let hidden_inline = ctx
                    .eval_module(
                        r#"const o = {}; Object.defineProperty(o, "h", { value: 1, enumerable: false }); return o;"#,
                        "hidden_inline.js",
                    )
                    .unwrap();
                assert!(collect_own(ctx, hidden_inline).is_empty());

                // Shaped* plain ASCII + skipped non-enumerable & symbol
                let shaped = ctx
                    .eval_module(
                        r#"
                        const o = { first: 1, second: 2, third: 3, [Symbol.toStringTag]: 9 };
                        Object.defineProperty(o, "secret", { value: 99, enumerable: false });
                        return o;
                        "#,
                        "shaped_ascii.js",
                    )
                    .unwrap();
                assert_eq!(
                    collect_own(ctx, shaped),
                    vec![
                        ("first".to_owned(), 1.0),
                        ("second".to_owned(), 2.0),
                        ("third".to_owned(), 3.0),
                    ]
                );

                // Shaped* with mixed integer + string keys (must emit ascending indices first)
                let mixed = ctx
                    .eval_module(r#"return { b: 1, "2": 2, a: 3, "0": 4 };"#, "mixed.js")
                    .unwrap();
                assert_eq!(
                    collect_own(ctx, mixed),
                    vec![
                        ("0".to_owned(), 4.0),
                        ("2".to_owned(), 2.0),
                        ("b".to_owned(), 1.0),
                        ("a".to_owned(), 3.0),
                    ]
                );

                // Shaped* with non-ASCII UTF-8 and MARK keys
                let mark_key = format!("m{}k", crate::strings::MARK);
                let unicode = ctx.object();
                ctx.set(unicode, "café", Val::num(1.0)).unwrap();
                ctx.set(unicode, "日本語", Val::num(2.0)).unwrap();
                ctx.set(unicode, &mark_key, Val::num(3.0)).unwrap();
                assert_eq!(
                    collect_own(ctx, unicode),
                    vec![
                        ("café".to_owned(), 1.0),
                        ("日本語".to_owned(), 2.0),
                        (mark_key, 3.0),
                    ]
                );
            })
            .unwrap();
    }
}
