//! Single-threaded Rust objects in a live session.
use crate::{
    Args, HostCtx, Val,
    object::{ENUMERABLE, FastMath, Kind, Obj, SYM_LAST},
    strings::Atom,
    value::{Id, Slot, Value},
    vm::{FrameKind, Res, Vm},
};
use rustc_hash::FxHashMap;
use std::{borrow::Cow, rc::Rc};

/// A string key whose atom number is stable within one live session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PropKey(Atom);
impl PropKey {
    pub fn atom(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostClassId {
    live: u64,
    index: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parent {
    Object,
    Function,
    Array,
}

/// What a typed function takes or gives as it is, without the host's conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Fit {
    /// What the host says: it converts each, see [`HostClass::convert`].
    Ask = 1,
    /// All but objects, for which that is so.
    Any,
    Number,
    /// A number that is a 32-bit integer.
    Int,
    String,
    Bool,
    Undefined,
}

impl Fit {
    /// Whether that is so without a look at the heap or asking the host.
    #[inline(always)]
    pub(crate) fn takes(self, v: Slot) -> bool {
        match self {
            Self::Ask => false,
            Self::Any => v.obj().is_none() && !v.is_lbl(),
            Self::Number => v.is_num(),
            Self::Int => v.is_num() && f64::from(v.f() as i32).to_bits() == v.f().to_bits(),
            Self::String => v.is_str(),
            Self::Bool => v == Slot::TRUE || v == Slot::FALSE,
            Self::Undefined => v == Slot::UNDEF,
        }
    }
}

/// The types of a function's result and its parameters, a [`Fit`] in each four bits. By default it has none, and
/// takes and gives everything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Types(u32);

impl Types {
    /// `None` for more parameters than there is room for.
    pub fn new(result: Fit, params: impl IntoIterator<Item = Fit>) -> Option<Self> {
        let mut all = result as u32;
        for (i, fit) in params.into_iter().enumerate() {
            all |= (fit as u32).checked_shl(4 * (i as u32 + 1))?;
        }
        Some(Self(all))
    }

    #[inline(always)]
    pub(crate) fn is_some(self) -> bool {
        self.0 != 0
    }

    /// Of the result with 0, and then of each parameter.
    #[inline(always)]
    pub(crate) fn at(self, i: usize) -> Option<Fit> {
        let bits = self.0.checked_shr(4 * i as u32).unwrap_or(0) & 15;
        [Fit::Ask, Fit::Any, Fit::Number, Fit::Int, Fit::String, Fit::Bool, Fit::Undefined]
            .into_iter()
            .find(|fit| *fit as u32 == bits)
    }
}

/// See [`HostClass::call_target`].
pub struct CallTarget<'a> {
    pub function: Val<'a>,
    pub this: Val<'a>,
    pub types: Types,
}

/// Missing reads fall through to the prototype. Return Some(Val::undefined())
/// to shadow an inherited property. A rejected write throws TypeError.
/// Canonical array indices (including strings) use the index hooks.
#[allow(unused_variables)]
pub trait HostClass: 'static {
    fn parent(&self) -> Parent {
        if self.callable() {
            Parent::Function
        } else {
            Parent::Object
        }
    }
    fn equals(&self, ctx: &mut HostCtx<'_>, a: u64, b: u64) -> bool {
        a == b
    }
    /// What `Object.prototype.toString` calls it.
    fn tag(&self, handle: u64) -> &'static str {
        if self.callable() { "Function" } else { "Object" }
    }
    /// The name in a function's text.
    fn name(&self, handle: u64) -> String {
        String::new()
    }
    /// Whether `[].concat(o)` takes its items.
    fn spreads(&self) -> bool {
        false
    }
    /// Test a value against this host object on the right of instanceof.
    /// None continues ordinary JS dispatch, including the callable check.
    fn has_instance<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        value: Val<'a>,
    ) -> Option<Result<bool, Val<'a>>> {
        None
    }

    fn to_primitive<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        hint: crate::PrimitiveHint,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok(None)
    }

    fn get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        key: PropKey,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        Ok(None)
    }
    fn set<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        key: PropKey,
        value: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        Ok(false)
    }
    fn get_index<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        index: u32,
    ) -> Result<Option<Val<'a>>, Val<'a>> {
        let k = ctx.prop_key(&index.to_string());
        self.get(ctx, handle, k)
    }
    fn set_index<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        index: u32,
        value: Val<'a>,
    ) -> Result<bool, Val<'a>> {
        let k = ctx.prop_key(&index.to_string());
        self.set(ctx, handle, k, value)
    }
    /// Override to avoid invoking a getter during membership tests.
    fn has<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Result<bool, Val<'a>> {
        if let Some(i) = ctx.vm().atoms.index(key.0) {
            return Ok(self.get_index(ctx, handle, i)?.is_some());
        }
        Ok(self.get(ctx, handle, key)?.is_some())
    }
    /// Own enumerable strings in insertion order.
    fn own_keys<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64) -> Result<Vec<PropKey>, Val<'a>> {
        Ok(Vec::new())
    }
    /// Own strings that are not enumerable: `Object.getOwnPropertyNames` lists them after the others.
    fn hidden_keys(&self) -> &'static [&'static str] {
        &[]
    }
    fn delete<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        key: PropKey,
    ) -> Result<bool, Val<'a>> {
        Ok(!self.has(ctx, handle, key)?)
    }
    /// A program put something on the object itself: a property of its own, another prototype, or that it takes no
    /// more, or it is the key of a `WeakMap` or `WeakSet`. Gone with the object, so a host that gives another one for
    /// the same handle later has to keep this one.
    fn has_own(&self, ctx: &mut HostCtx<'_>, handle: u64) {}
    /// Shared methods installed once on the prototype, including e.g. toString.
    fn methods(&self) -> &'static [&'static str] {
        &[]
    }
    fn call_method<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        key: PropKey,
        args: Args<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        Err(ctx.type_error("Unknown host method"))
    }
    /// An array method is about to write to this list, which nothing of it has read yet. `at_end` is for `push` and
    /// `pop`, and `new` what it puts in. Gives what of that fits, or `None` for all. An error ends the method before its
    /// first write.
    fn edit<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        at_end: bool,
        new: &[Val<'a>],
    ) -> Result<Option<Vec<Val<'a>>>, Val<'a>> {
        Ok(None)
    }
    fn callable(&self) -> bool {
        false
    }
    /// A regular JS closure and receiver to run directly on the VM stack for a
    /// bytecode call. Leave the host wrapper visible to property reads and JS
    /// identity checks. None keeps the usual host call, including conversions.
    /// So does a call with more or fewer arguments than it has types for.
    fn call_target<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        this: Val<'a>,
    ) -> Result<Option<CallTarget<'a>>, Val<'a>> {
        Ok(None)
    }
    /// For the function of [`Self::call_target`], makes `v` what the type of its parameter `param` takes, or without
    /// one the type of its result. That function has ended then, and an error is one of the call.
    fn convert<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        param: Option<usize>,
        v: Val<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        Ok(v)
    }
    fn call<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        args: Args<'a>,
    ) -> Result<Val<'a>, Val<'a>> {
        Err(ctx.type_error("Host object is not callable"))
    }
    /// Once per wrapper, on sweep or session drop.
    fn finalize(&self, handle: u64) {}
}

/// What a call of a host object runs.
#[derive(Clone, Copy, Default)]
pub(crate) struct Target {
    pub callee: Id,
    pub this: Slot,
    pub types: Types,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct HostObject {
    pub class: usize,
    pub handle: u64,
    pub callable: bool,
    pub list: bool,
}

#[derive(Default)]
pub(crate) struct Registry {
    pub prototypes: Vec<Id>,
    wrappers: FxHashMap<(usize, u64), Id>,
    // GC recycles atom numbers. Root the ones handed to Rust.
    pinned: Vec<bool>,
    pub keys: Vec<Atom>,
    pending: Vec<HostObject>,
}
impl Registry {
    pub fn table_bytes(&self) -> usize {
        use crate::mem_stats::{hash_table_bytes, vec_bytes};
        vec_bytes(&self.prototypes)
            + vec_bytes(&self.pinned)
            + vec_bytes(&self.keys)
            + vec_bytes(&self.pending)
            + hash_table_bytes::<((usize, u64), Id)>(self.wrappers.capacity())
    }

    pub fn sweep(&mut self, obj: HostObject, id: Id) {
        let key = (obj.class, obj.handle);
        if self.wrappers.get(&key) == Some(&id) {
            self.wrappers.remove(&key);
            self.pending.push(obj);
        }
    }
    pub fn tighten(&mut self) {
        self.wrappers.shrink_to_fit()
    }
    pub fn finish(&mut self, live: u64) {
        for obj in self.pending.drain(..) {
            if let Some(class) = crate::live_session::host_class(live, obj.class) {
                class.finalize(obj.handle)
            }
        }
    }
    pub fn close(&mut self, live: u64) {
        self.finish(live);
        for ((index, handle), _) in self.wrappers.drain() {
            if let Some(class) = crate::live_session::host_class(live, index) {
                class.finalize(handle)
            }
        }
    }
}

impl crate::live_session::Look<'_> {
    /// Whether neither the wrapper of a handle nor its prototypes have a property of that name. Without a wrapper it
    /// is up to the prototypes alone.
    pub fn absent_host_field(self, class: HostClassId, handle: Option<u64>, name: &str) -> bool {
        let vm = self.0;
        let Some(live) = vm.live.as_ref().filter(|l| l.live_id == class.live) else { return false };
        let wrapper = handle.and_then(|h| live.classes.wrappers.get(&(class.index, h)).copied());
        let start = wrapper
            .filter(|id| !vm.gc_is_doomed(Value::Obj(*id)))
            .or_else(|| live.classes.prototypes.get(class.index).copied());
        start.is_some_and(|id| crate::session::absent_field(vm, id, name))
    }
}

impl<'a> HostCtx<'a> {
    /// Register once per class, inside a LiveSession.
    pub fn register_host_class(&mut self, class: impl HostClass) -> Result<HostClassId, Val<'a>> {
        let Some(live) = self.vm().live.as_ref() else {
            return Err(self.type_error("Host classes require a LiveSession"));
        };
        let id = HostClassId {
            live: live.live_id,
            index: live.classes.prototypes.len(),
        };
        let class = Rc::new(class);
        let parent = match class.parent() {
            Parent::Object => self.vm().realm.object_proto,
            Parent::Array => self.vm().realm.array_proto,
            Parent::Function => self.vm().realm.function_proto,
        };
        let pid = self.vm_mut().alloc(Obj::new(Some(parent), Kind::Ordinary));
        for &name in class.methods() {
            let key = self.prop_key(name);
            let method = class.clone();
            let f = self.local_fn(name, move |ctx, args| {
                let Some((receiver, handle)) = ctx.as_host_object(args.this()) else {
                    return Err(ctx.type_error("Expected a host receiver"));
                };
                if receiver != id {
                    return Err(ctx.type_error("Incompatible host receiver"));
                }
                method.call_method(ctx, handle, key, args)
            })?;
            self.vm_mut().mark_class_method(f.v(), id.index, key);
            self.vm_mut().define_hidden(pid, key.0, f.v());
        }
        crate::live_session::install_host_class(id.live, class);
        let vm = self.vm_mut();
        if vm.heap.marking {
            vm.gc_shade_value(Value::Obj(pid));
        }
        vm.live.as_mut().unwrap().classes.prototypes.push(pid);
        Ok(id)
    }

    pub fn host_prototype(&self, class: HostClassId) -> Option<Val<'a>> {
        let live = self.vm().live.as_ref()?;
        if class.live != live.live_id {
            return None;
        }
        Some(Val::of(Value::Obj(
            *live.classes.prototypes.get(class.index)?,
        )))
    }

    /// The wrapper of a handle, unless it was never made or awaits its finalizer.
    pub fn live_host_object(&mut self, class: HostClassId, handle: u64) -> Option<Val<'a>> {
        let vm = self.vm_mut();
        let live = vm.live.as_ref().filter(|l| l.live_id == class.live)?;
        let v = Value::Obj(*live.classes.wrappers.get(&(class.index, handle))?);
        if vm.gc_is_doomed(v) {
            return None;
        }
        if vm.heap.marking {
            vm.gc_shade_value(v);
        }
        Some(Val::of(v))
    }

    /// Weakly intern a wrapper. Foreign class ids throw TypeError.
    pub fn host_object(&mut self, class: HostClassId, handle: u64) -> Result<Val<'a>, Val<'a>> {
        let Some(Value::Obj(proto)) = self.host_prototype(class).map(Val::v) else {
            return Err(self.type_error("Foreign host class"));
        };
        let vm = self.vm_mut();
        let key = (class.index, handle);
        if let Some(&id) = vm.live.as_ref().unwrap().classes.wrappers.get(&key) {
            let v = Value::Obj(id);
            if !vm.gc_is_doomed(v) {
                if vm.heap.marking {
                    vm.gc_shade_value(v);
                }
                return Ok(Val::of(v));
            }
            // An unswept white wrapper can no longer be resurrected.
            vm.live.as_mut().unwrap().classes.wrappers.remove(&key);
            vm.class(class.index).finalize(handle);
        }
        let obj = HostObject {
            class: class.index,
            handle,
            callable: vm.class(class.index).callable(),
            list: matches!(vm.class(class.index).parent(), Parent::Array),
        };
        let id = vm.alloc(Obj::new(Some(proto), Kind::HostObject(obj)));
        vm.live.as_mut().unwrap().classes.wrappers.insert(key, id);
        Ok(Val::of(Value::Obj(id)))
    }

    pub fn as_host_object(&self, value: Val<'a>) -> Option<(HostClassId, u64)> {
        let vm = self.vm();
        let id = vm.obj_through(value.v())?;
        let Kind::HostObject(obj) = vm.heap[id as usize].kind else {
            return None;
        };
        Some((
            HostClassId {
                live: vm.live.as_ref()?.live_id,
                index: obj.class,
            },
            obj.handle,
        ))
    }

    pub fn prop_key(&mut self, name: &str) -> PropKey {
        let atom = self.key(name);
        self.vm_mut().pin_key(atom)
    }

    pub fn prop_name(&self, key: PropKey) -> Option<Cow<'_, str>> {
        let s = self.vm().atoms.atom_str_get(key.0)?;
        if s == crate::strings::NO_ATOM {
            return None;
        }
        self.text(Val::of(Value::Str(s)))
    }
}

impl Vm {
    #[inline]
    pub(crate) fn class(&self, index: usize) -> Rc<dyn HostClass> {
        crate::live_session::host_class(self.live.as_ref().unwrap().live_id, index).unwrap()
    }

    #[inline]
    fn pin_key(&mut self, atom: Atom) -> PropKey {
        if let Some(live) = self.live.as_mut() {
            let reg = &mut live.classes;
            let i = atom as usize;
            if i >= reg.pinned.len() {
                reg.pinned.resize(i + 1, false)
            }
            if !reg.pinned[i] {
                reg.pinned[i] = true;
                reg.keys.push(atom);
                self.gc_shade_atom(atom);
            }
        }
        PropKey(atom)
    }

    #[inline]
    fn with_class<T>(
        &mut self,
        obj: HostObject,
        f: impl for<'a> FnOnce(&dyn HostClass, &mut HostCtx<'a>) -> Result<T, Val<'a>>,
    ) -> Result<T, Value> {
        if self.native_depth >= self.max_native_depth() {
            return Err(self.range_error("Maximum call stack size exceeded"));
        }
        let class = self.class(obj.class);
        self.native_depth += 1;
        let outer = std::mem::take(&mut self.op_access);
        let span = self.host_span();
        let mut ctx = HostCtx::new(self, span);
        let r = f(&*class, &mut ctx).map_err(|e| e.v());
        let (vm, span) = ctx.into_parts();
        vm.end_host_span(span);
        vm.op_access = outer;
        vm.native_depth -= 1;
        r
    }

    fn mark_class_method(&mut self, f: Value, class: usize, key: PropKey) {
        if let Value::Obj(id) = f
            && let Kind::Native { data, fast, .. } = &mut self.heap[id as usize].kind
            && *fast == FastMath::None
            && let Some(entry) = self.host.functions.get_mut(data.f() as usize)
            && let crate::host::Callee::Local { method, .. } = &mut entry.f
        {
            (*method, *fast) = (Some((class, key)), FastMath::ClassMethod);
        }
    }

    /// Calls a method of a host class whose receiver and few arguments are on the stack from `fpos + 1`. `None` for
    /// what goes the long way.
    #[inline(never)]
    pub(crate) fn call_class_method(&mut self, id: Id, fpos: usize, argc: usize) -> Result<Option<Slot>, Value> {
        let Kind::Native { data, .. } = self.heap[id as usize].kind else { return Ok(None) };
        let Some(crate::host::Callee::Local { live_id, method: Some((class, key)), .. }) =
            self.host.functions.get(data.f() as usize).map(|e| &e.f)
        else {
            return Ok(None);
        };
        let (class, key) = (*class, *key);
        let this = self.stack[fpos + 1];
        let Some(&Kind::HostObject(obj)) = this.obj().map(|id| &self.heap[id as usize].kind) else { return Ok(None) };
        let mut args = [Value::Undef; 3];
        if obj.class != class
            || argc > args.len()
            || self.live.as_deref().is_none_or(|l| l.live_id != *live_id)
            || self.host.shared.watched()
        {
            return Ok(None);
        }
        for (arg, v) in args.iter_mut().zip(&self.stack[fpos + 2..fpos + 2 + argc]) {
            *arg = v.get();
        }
        self.long_step();
        let class = self.class(class);
        let outer = std::mem::take(&mut self.op_access);
        let span = self.host_span();
        let mut ctx = HostCtx::new(self, span);
        let r = class.call_method(&mut ctx, obj.handle, key, Args::new(this.get(), &args[..argc]));
        let r = r.map(|v| Some(v.slot())).map_err(|e| e.v());
        let (vm, span) = ctx.into_parts();
        vm.end_host_span(span);
        vm.op_access = outer;
        r
    }

    pub(crate) fn host_call_target(
        &mut self,
        id: Id,
        obj: HostObject,
        receiver: Slot,
    ) -> Result<Option<Target>, Value> {
        if let Some(target) = self.scope_values.target(id, receiver) {
            return Ok(target);
        }
        let this = receiver.get();
        let round = self.scope_values.round();
        let target = self.with_class(obj, |class, ctx| {
            let Some(t) = class.call_target(ctx, obj.handle, Val::of(this))? else {
                return Ok(None);
            };
            let function = t.function.v().as_obj();
            let Some(callee) = function.filter(|id| matches!(ctx.vm().heap[*id as usize].kind, Kind::Closure(_)))
            else {
                return Err(ctx.type_error("Expected a closure"));
            };
            Ok(Some(Target { callee, this: Slot::pack(t.this.v()), types: t.types }))
        });
        let keep = self.scope_values.resume(round);
        if !self.heap.marking {
            match target {
                Ok(Some(target)) if keep == crate::functions::Keep::Target => {
                    self.scope_values.remember_target(id, receiver, target)
                }
                Ok(None) if keep == crate::functions::Keep::Always => self.scope_values.remember_no_target(id),
                _ => {}
            }
        }
        target
    }

    /// Runs the typed function that a call of `id` stands for, or with another number of arguments the usual call.
    #[inline(never)]
    pub(crate) fn call_typed(
        &mut self,
        id: Id,
        target: Target,
        fpos: usize,
        argc: usize,
    ) -> Result<bool, Value> {
        let Target { callee, this, types } = target;
        let (Kind::HostObject(obj), Kind::Closure(c)) =
            (&self.heap[id as usize].kind, &self.heap[callee as usize].kind)
        else {
            return Err(self.type_error("Expected a closure"));
        };
        let (obj, args) = (*obj, fpos + 2);
        // What these return at once isn't the result.
        let ends_later = c.proto.is_async || c.proto.is_generator;
        if ends_later || argc > 0 && types.at(argc).is_none() || types.at(argc + 1).is_some() {
            return crate::suspend::call_host_object(self, id, fpos, argc);
        }
        for i in 0..argc {
            let v = self.stack[args + i];
            if !types.at(i + 1).is_some_and(|fit| fit.takes(v)) {
                self.stack[args + i] = Slot::pack(self.host_convert(obj, Some(i), v.get())?);
            }
        }
        // A collection would run before the frame holds `id`.
        if self.budget.get() <= 1 {
            return crate::suspend::call_host_object(self, id, fpos, argc);
        }
        self.stack[fpos] = Slot::pack(Value::Obj(callee));
        self.stack[fpos + 1] = this;
        let at = self.frames.len();
        self.push_closure_frame(callee, fpos, argc, false)?;
        if let Some(result) = types.at(0) {
            self.frames[at].kind = FrameKind::Typed(id, result);
        }
        Ok(true)
    }

    /// Whether a call of `id` with these only has to check its result, as its types take the arguments as they are.
    #[inline]
    pub(crate) fn takes_as_is(&self, id: Id, target: &Target, args: std::ops::Range<usize>) -> bool {
        let args = &self.stack[args];
        let (Kind::HostObject(obj), Kind::Closure(c)) =
            (&self.heap[id as usize].kind, &self.heap[target.callee as usize].kind)
        else {
            return false;
        };
        let fits = |(i, v): (usize, &Slot)| {
            let known = || v.obj().is_some_and(|v| self.scope_values.fits(*obj, Some(i), v));
            target.types.at(i + 1).is_some_and(|fit| fit.takes(*v) || known())
        };
        target.types.at(args.len() + 1).is_none()
            && !c.proto.is_async
            && !c.proto.is_generator
            && args.iter().enumerate().all(fits)
    }

    fn host_convert(&mut self, obj: HostObject, param: Option<usize>, v: Value) -> Result<Value, Value> {
        let given = v.as_obj();
        if given.is_some_and(|id| self.scope_values.fits(obj, param, id)) {
            return Ok(v);
        }
        let round = self.scope_values.round();
        let v = self.with_class(obj, |c, ctx| Ok(c.convert(ctx, obj.handle, param, Val::of(v))?.v()));
        if self.scope_values.resume(round) == crate::functions::Keep::Always
            && !self.heap.marking
            && let (Some(id), Ok(v)) = (given, &v)
            && v.as_obj() == given
        {
            self.scope_values.remember_fit(obj, param, id)
        }
        v
    }

    /// The innermost frame, of a typed function, returned `v`. Gives the result of the call.
    #[inline(never)]
    pub(crate) fn end_typed(&mut self, v: Slot) -> Result<Slot, Value> {
        let Some(frame) = self.frames.pop() else { return Ok(v) };
        self.stack.truncate(frame.base - 2);
        self.handlers.truncate(frame.hbase as usize);
        let kind = frame.kind;
        self.retire_frame(frame);
        match kind {
            FrameKind::Typed(f, fit) if !fit.takes(v) => match self.heap[f as usize].kind {
                Kind::HostObject(obj) => self.host_convert(obj, None, v.get()).map(Slot::pack),
                _ => Ok(v),
            },
            _ => Ok(v),
        }
    }

    pub(crate) fn host_instance(
        &mut self,
        obj: HostObject,
        value: Value,
    ) -> Result<Option<bool>, Value> {
        self.with_class(obj, |c, ctx| {
            c.has_instance(ctx, obj.handle, Val::of(value)).transpose()
        })
    }

    pub(crate) fn host_tag(&mut self, obj: HostObject) -> Result<&'static str, Value> {
        self.with_class(obj, |c, _| Ok(c.tag(obj.handle)))
    }

    pub(crate) fn host_name(&mut self, obj: HostObject) -> Result<String, Value> {
        self.with_class(obj, |c, _| Ok(c.name(obj.handle)))
    }

    pub(crate) fn host_spreads(&mut self, obj: HostObject) -> Result<bool, Value> {
        self.with_class(obj, |c, _| Ok(c.spreads()))
    }

    pub(crate) fn host_primitive(
        &mut self,
        obj: HostObject,
        hint: crate::PrimitiveHint,
    ) -> Result<Option<Value>, Value> {
        let v = self.with_class(obj, |c, ctx| {
            Ok(c.to_primitive(ctx, obj.handle, hint)?.map(|v| v.v()))
        })?;
        if matches!(v, Some(Value::Obj(_) | Value::Token(_))) {
            return Err(self.type_error("Expected a primitive value"));
        }
        Ok(v)
    }

    pub(crate) fn equal_values(&mut self, a: &Value, b: &Value) -> bool {
        if let (Value::Obj(x), Value::Obj(y)) = (*a, *b)
            && x != y
            && let Kind::HostObject(left) = self.heap[x as usize].kind
            && let Kind::HostObject(right) = self.heap[y as usize].kind
            && left.class == right.class
        {
            return self
                .with_class(left, |c, ctx| Ok(c.equals(ctx, left.handle, right.handle)))
                .unwrap_or(false);
        }
        self.strict_eq(a, b)
    }

    pub(crate) fn host_index(
        &mut self,
        obj: HostObject,
        index: u32,
    ) -> Result<Option<Value>, Value> {
        let round = self.scope_values.round();
        let r = self.with_class(obj, |c, ctx| {
            Ok(c.get_index(ctx, obj.handle, index)?.map(|v| v.v()))
        });
        self.scope_values.resume(round);
        r
    }

    pub(crate) fn host_set_index(
        &mut self,
        obj: HostObject,
        index: u32,
        value: Value,
    ) -> Result<(), Value> {
        if self.with_class(obj, |c, ctx| {
            c.set_index(ctx, obj.handle, index, Val::of(value))
        })? {
            Ok(())
        } else {
            Err(self.type_error("Host index is not writable"))
        }
    }

    pub(crate) fn host_edit(
        &mut self,
        obj: HostObject,
        at_end: bool,
        new: &[Value],
    ) -> Result<Option<Vec<Value>>, Value> {
        self.with_class(obj, |c, ctx| {
            let new: Vec<_> = new.iter().copied().map(Val::of).collect();
            let fit = c.edit(ctx, obj.handle, at_end, &new)?;
            Ok(fit.map(|all| all.into_iter().map(|v| v.v()).collect()))
        })
    }

    pub(crate) fn host_get(&mut self, obj: HostObject, key: Atom) -> Result<Option<Slot>, Value> {
        if self.atoms.is_symbol(key) {
            return Ok(None);
        }
        if let Some(i) = self.atoms.index(key) {
            return Ok(self.host_index(obj, i)?.map(Slot::pack));
        }
        if let Some(v) = self.scope_values.answer(obj, key) {
            return Ok(Some(v).filter(|v| !v.is_uninit()));
        }
        let k = self.pin_key(key);
        let round = self.scope_values.round();
        let r = self.with_class(obj, |c, ctx| Ok(c.get(ctx, obj.handle, k)?.map(Val::slot)));
        // As in `read_scope`: the collector doesn't look at what is kept.
        let known = match &r {
            Ok(v) if !self.heap.marking => Some(v.unwrap_or(Slot::UNINIT)),
            _ => None,
        };
        self.scope_values.read_member(round, obj, key, known);
        r
    }

    pub(crate) fn host_set(&mut self, obj: HostObject, key: Atom, v: Slot) -> Result<(), Value> {
        if let Some(i) = self.atoms.index(key) {
            return self.host_set_index(obj, i, v.get());
        }
        let k = self.pin_key(key);
        let round = self.scope_values.round();
        let is_set = self.with_class(obj, |c, ctx| c.set(ctx, obj.handle, k, Val::of_slot(v)))?;
        self.scope_values.wrote_member(round, obj, key, v);
        if is_set {
            Ok(())
        } else {
            Err(self.type_error("Host property is not writable"))
        }
    }

    /// See [`HostClass::has_own`].
    pub(crate) fn note_own(&mut self, id: Id) -> Result<(), Value> {
        let Kind::HostObject(obj) = self.heap[id as usize].kind else {
            return Ok(());
        };
        self.with_class(obj, |c, ctx| {
            c.has_own(ctx, obj.handle);
            Ok(())
        })
    }

    /// What a program put on an object of the host itself: whether it is enumerable, by its name.
    pub(crate) fn own_of_host(&self, id: Id) -> impl Iterator<Item = (Atom, bool)> + '_ {
        let props = self.heap[id as usize].props.iter(&self.shapes);
        props.map(|p| (p.key, p.flags & ENUMERABLE != 0))
    }

    pub(crate) fn host_has(&mut self, id: Id, key: Atom) -> Result<bool, Value> {
        if matches!(self.heap[id as usize].kind, Kind::Proxy(_)) {
            let k = crate::conversion::key_value(self, key);
            let d = self.reflect("getOwnPropertyDescriptor", &[Value::Obj(id), k])?;
            return Ok(!matches!(d, Value::Undef));
        }
        if let Kind::HostObject(obj) = self.heap[id as usize].kind
            && !self.atoms.is_symbol(key)
            && self.host_class_has(obj, key)?
        {
            return Ok(true);
        }
        Ok(self.has_own(id, key))
    }

    /// Whether the host itself has it.
    pub(crate) fn host_class_has(&mut self, obj: HostObject, key: Atom) -> Result<bool, Value> {
        let k = self.pin_key(key);
        self.with_class(obj, |c, ctx| c.has(ctx, obj.handle, k))
    }

    pub(crate) fn host_delete(&mut self, obj: HostObject, key: Atom) -> Result<bool, Value> {
        let k = self.pin_key(key);
        self.with_class(obj, |c, ctx| c.delete(ctx, obj.handle, k))
    }

    /// The host's names, and then what a program put on the object itself.
    pub(crate) fn host_keys(&mut self, id: Id, obj: HostObject) -> Result<Vec<Atom>, Value> {
        let keys = self.with_class(obj, |c, ctx| c.own_keys(ctx, obj.handle))?;
        let reg = &self.live.as_ref().unwrap().classes;
        let mut seen = rustc_hash::FxHashSet::default();
        let mut out = Vec::with_capacity(keys.len());
        for PropKey(k) in keys {
            if k <= SYM_LAST || reg.pinned.get(k as usize) != Some(&true) {
                return Err(self.type_error("Invalid host property key"));
            }
            if seen.insert(k) {
                out.push(k)
            }
        }
        let own = self.own_of_host(id).filter(|&(k, listed)| listed && !self.atoms.is_symbol(k));
        out.extend(own.map(|(k, _)| k).filter(|&k| seen.insert(k)));
        out.sort_by_key(|&k| self.atoms.index(k).unwrap_or(u32::MAX));
        Ok(out)
    }
}

pub(crate) fn call_host_object(vm: &mut Vm, this: Value, args: &[Value], id: Id) -> Res {
    let Kind::HostObject(obj) = vm.heap[id as usize].kind else {
        unreachable!()
    };
    let class = vm.class(obj.class);
    let round = vm.scope_values.round();
    let outer = crate::suspend::enter_call(vm);
    let span = vm.host_span();
    let mut ctx = HostCtx::new(vm, span);
    let r = class
        .call(&mut ctx, obj.handle, Args::new(this, args))
        .map(|v| v.v())
        .map_err(|e| e.v());
    let (vm, span) = ctx.into_parts();
    vm.end_host_span(span);
    vm.scope_values.resume(round);
    crate::suspend::leave_call(vm, outer);
    r
}
