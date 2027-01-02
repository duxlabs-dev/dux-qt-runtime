//! Indexed functions compiled together from byte ranges of the original document.
//! A loaded set belongs to one LiveSession. Slot numbers are local to the unit.
//! Use function_value for an escaping callback, and call_function for direct entry.
use crate::{
    DecodeError, HostCtx, SharedBytes, Val,
    bytecode::{ModuleSource, Program, SourceCode, SourceText},
    host_object::{HostObject, Target},
    module_bytes,
    strings::{Atom, ModuleStrings},
    value::{Id, Slot, Value},
    vm::{Bases, Res, Vm},
};
use std::{
    cell::{Cell, OnceCell},
    ops::Range,
    rc::Rc,
    sync::Arc,
};

/// A function of the host's in a call of the program, for `stack`.
pub struct HostFrame {
    /// How many frames of the program were there when it began, see [`HostCtx::depth`].
    pub depth: usize,
    pub name: Option<String>,
    pub file: String,
    pub line: u32,
    pub column: u32,
}

/// Hooks may reenter the session. A failed typeof lookup produces undefined. `called` tells that the name itself is
/// called, so that its function can come with its `this`.
pub trait ScopeHost: 'static {
    /// The host's functions in progress, the innermost last.
    fn frames(&self) -> Vec<HostFrame> {
        Vec::new()
    }
    fn scope_get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
        called: bool,
    ) -> Result<Val<'a>, Val<'a>>;
    fn scope_set<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
        value: Val<'a>,
    ) -> Result<(), Val<'a>>;
    /// Return the value whose type should be reported.
    fn scope_type_of<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
    ) -> Val<'a> {
        self.scope_get(ctx, unit, scope, slot, false)
            .unwrap_or_else(|_| Val::undefined())
    }
}

/// The scope, unit and slot of a name.
type Name = (u64, u32, u32);

/// In `ProtoMeta::callees`, until the names are resolved: this reads a name that is called.
pub(crate) const CALLED: &str = "()";
/// The same in the slot of an [`Op::ScopeGet`](crate::bytecode::Op::ScopeGet).
pub(crate) const CALLED_BIT: u32 = 1 << 31;
/// In the slot of what is kept of a called name with a `this`.
const ON_BIT: u32 = 1 << 30;
/// The same of that `this`. It is kept at another place.
const THIS_BITS: u32 = 1 << 29 | 16;

/// Takes the marks of names that are called out again: where those are read.
pub(crate) fn take_called(meta: &mut crate::bytecode::ProtoMeta) -> Vec<u32> {
    if !meta.sites.get().callees.iter().any(|(_, name)| &**name == CALLED) {
        return Vec::new();
    }
    let callees = &mut meta.sites.make_mut().callees;
    let (marks, others): (Vec<_>, Vec<_>) =
        std::mem::take(callees).into_iter().partition(|(_, name)| &**name == CALLED);
    *callees = others.into();
    marks.into_iter().map(|(pc, _)| pc).collect()
}

/// The last names read from the host that it let the VM keep, mostly until host code runs again.
pub(crate) struct ScopeValues {
    /// The reads kept, each where its name's hash puts it, and the round it was made in.
    kept: [Kept; Self::ROOM],
    calls: [Called; 16],
    /// What the host said typed functions take, or give, as it is.
    fits: [Fitting; 8],
    /// The same for what was read of the host's objects.
    members: [Known; Self::ROOM],
    /// Counts the writes after which only the objects among them count.
    writes: u64,
    /// What lasts beyond a round was read while this was the same.
    lasting: Lasting,
    round: u64,
    /// The same for `members`, which the host can end alone.
    members_round: u64,
    last: u64,
    keep: Keep,
    /// What the function is called on that a called name gave, where the host says so.
    on: Value,
}

#[derive(Clone, Copy)]
struct Kept {
    round: u64,
    /// As in `Known`.
    lasting: u64,
    name: Name,
    value: Slot,
    writes: u64,
}

// Like a scope read, a target lasts at most until the next host change,
// reentry or GC. These are heap indices, never roots of their own.
#[derive(Clone, Copy, Default)]
struct Called {
    round: u64,
    /// As in `Known`, of an object that has none: `target` counts only in the round.
    lasting: u64,
    object: Id,
    receiver: Slot,
    target: Target,
}

/// An object that the host gave back as it was for one parameter of a function, or as its result.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Fitting {
    lasting: u64,
    handle: u64,
    class: usize,
    param: Option<usize>,
    object: Id,
}

/// Ends what the host said would last ([`HostCtx::keep_always`]), from wherever it is.
#[derive(Clone, Debug)]
pub struct Lasting(Arc<std::sync::atomic::AtomicU64>);
impl Lasting {
    pub fn end(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    #[inline(always)]
    fn now(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Where the rounds were before host code ran.
#[derive(Clone, Copy)]
pub(crate) struct Round {
    names: u64,
    members: u64,
}

/// A property of a host object, in the round it was read in.
#[derive(Clone, Copy)]
struct Known {
    round: u64,
    /// What `Lasting` was if it stays beyond the round, or else 0.
    lasting: u64,
    class: usize,
    handle: u64,
    key: Atom,
    value: Slot,
    writes: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Keep {
    #[default]
    Nothing,
    Earlier,
    All,
    Target,
    Objects,
    /// The same, and what was written is there to read.
    Written,
    Always,
    /// Of what was read before, all but properties of objects.
    Names,
}

impl Default for ScopeValues {
    fn default() -> Self {
        Self {
            kept: [Kept { round: 0, lasting: 0, name: (0, 0, 0), value: Slot::UNDEF, writes: 0 }; Self::ROOM],
            calls: [Called::default(); 16],
            fits: [Fitting::default(); 8],
            members: [Known {
                round: 0,
                lasting: 0,
                class: 0,
                handle: 0,
                key: 0,
                value: Slot::UNDEF,
                writes: 0,
            }; Self::ROOM],
            writes: 0,
            lasting: Lasting(Arc::new(1.into())),
            round: 1,
            members_round: 1,
            last: 1,
            keep: Keep::Nothing,
            on: Value::Undef,
        }
    }
}

impl ScopeValues {
    const ROOM: usize = 32;

    /// What was read before no longer counts, unless `read` takes that back.
    #[inline(always)]
    pub fn clear(&mut self) {
        self.last += 1;
        self.round = self.last;
        self.members_round = self.last;
        self.keep = Keep::Nothing;
    }

    /// Nothing counts any more, whatever the host said: a collection begins.
    pub fn forget(&mut self) {
        self.lasting.end();
        self.clear();
    }

    #[inline(always)]
    fn place((scope, unit, slot): Name) -> usize {
        (scope as usize ^ (unit as usize).wrapping_mul(7) ^ slot as usize) % Self::ROOM
    }

    #[inline(always)]
    pub fn get(&self, unit: u32, scope: u64, slot: u32) -> Option<Slot> {
        let name = (scope, unit, slot);
        let kept = &self.kept[Self::place(name)];
        ((kept.round == self.round || kept.lasting == self.lasting.now())
            && kept.name == name
            && (kept.writes == self.writes || kept.value.obj().is_some()))
        .then_some(kept.value)
    }

    /// Writes a called name's function and its `this`, if it has one.
    #[inline(never)]
    pub fn called(&self, unit: u32, scope: u64, slot: u32, to: &mut [Slot]) -> bool {
        if slot & CALLED_BIT != 0
            && let [f, on, ..] = to
            && let slot = slot | ON_BIT
            && let Some(known) = self.get(unit, scope, slot)
            && let Some(known_on) = self.get(unit, scope, slot ^ THIS_BITS)
        {
            (*f, *on) = (known, known_on);
            return true;
        }
        false
    }

    #[inline(always)]
    pub fn round(&self) -> Round {
        Round { names: self.round, members: self.members_round }
    }

    /// After host code that began in `round`: what was read before it counts again if it said so.
    #[inline(always)]
    pub fn resume(&mut self, round: Round) -> Keep {
        let keep = std::mem::take(&mut self.keep);
        if keep != Keep::Nothing {
            self.round = round.names;
        }
        if !matches!(keep, Keep::Nothing | Keep::Names) {
            self.members_round = round.members;
            self.writes += u64::from(matches!(keep, Keep::Objects | Keep::Written));
        }
        keep
    }

    /// After a write that began in `round`. What was read of the same name there is now `v`, if the host says so.
    #[inline]
    fn wrote(&mut self, round: Round, name: Name, v: Slot) {
        let at = Self::place(name);
        let kept = &self.kept[at];
        let is_known = kept.round == round.names && kept.name == name && kept.writes == self.writes;
        if self.resume(round) == Keep::Written && is_known {
            (self.kept[at].value, self.kept[at].writes) = (v, self.writes);
        }
    }

    /// The same for a property of `object`.
    #[inline]
    pub fn wrote_member(&mut self, round: Round, object: HostObject, key: Atom, v: Slot) {
        let at = Self::member_place(object, key);
        let known = &self.members[at];
        let is_known = known.round == round.members
            && known.key == key
            && (known.class, known.handle) == (object.class, object.handle)
            && known.writes == self.writes;
        if self.resume(round) == Keep::Written && is_known {
            (self.members[at].value, self.members[at].writes) = (v, self.writes);
        }
    }

    #[inline(always)]
    fn member_place(object: HostObject, key: Atom) -> usize {
        (object.handle as usize).wrapping_mul(5).wrapping_add(key as usize) % Self::ROOM
    }

    /// What the host gives for a name of it, if that still holds. `Uninit` where it said that there is none.
    #[inline(always)]
    pub fn answer(&self, object: HostObject, key: Atom) -> Option<Slot> {
        let known = &self.members[Self::member_place(object, key)];
        let is_lasting = known.lasting == self.lasting.now();
        ((known.round == self.members_round || is_lasting)
            && known.key == key
            && (known.class, known.handle) == (object.class, object.handle)
            // What a write may change: a value, and that there is none if the host didn't say always.
            && (known.writes == self.writes
                || known.value.obj().is_some()
                || known.value.is_uninit() && is_lasting))
            .then_some(known.value)
    }

    /// After a read of `object` that began in `round`.
    pub fn read_member(&mut self, round: Round, object: HostObject, key: Atom, v: Option<Slot>) {
        let keep = self.resume(round);
        if matches!(keep, Keep::All | Keep::Always)
            && let Some(value) = v
        {
            self.members[Self::member_place(object, key)] = Known {
                round: round.members,
                lasting: if keep == Keep::Always { self.lasting.now() } else { 0 },
                class: object.class,
                handle: object.handle,
                key,
                value,
                writes: self.writes,
            };
        }
    }

    #[inline]
    pub fn target(&self, object: Id, receiver: Slot) -> Option<Option<Target>> {
        let t = &self.calls[object as usize % self.calls.len()];
        if t.object != object {
            return None;
        }
        if t.lasting == self.lasting.now() {
            return Some(None);
        }
        (t.round == self.round && t.receiver == receiver).then_some(Some(t.target))
    }

    fn fitting(&self, f: HostObject, param: Option<usize>, object: Id) -> (usize, Fitting) {
        let at = (f.handle as usize).wrapping_mul(3).wrapping_add(param.unwrap_or(7)) % self.fits.len();
        (at, Fitting { lasting: self.lasting.now(), handle: f.handle, class: f.class, param, object })
    }

    #[inline]
    pub fn fits(&self, f: HostObject, param: Option<usize>, object: Id) -> bool {
        let (at, this) = self.fitting(f, param, object);
        self.fits[at] == this
    }

    pub fn remember_fit(&mut self, f: HostObject, param: Option<usize>, object: Id) {
        let (at, this) = self.fitting(f, param, object);
        self.fits[at] = this;
    }

    /// The host said that `object` never has one.
    pub fn remember_no_target(&mut self, object: Id) {
        let lasting = self.lasting.now();
        self.calls[object as usize % self.calls.len()] = Called { lasting, object, ..Default::default() };
    }

    pub fn remember_target(&mut self, object: Id, receiver: Slot, target: Target) {
        self.calls[object as usize % self.calls.len()] = Called {
            round: self.round,
            lasting: 0,
            object,
            receiver,
            target,
        };
    }

    /// After a read that began in `round`.
    fn read(&mut self, round: Round, name: Name, v: &Value) {
        let keep = self.resume(round);
        if matches!(keep, Keep::All | Keep::Always) {
            self.hold(name, v, keep == Keep::Always);
        }
    }

    fn hold(&mut self, name: Name, v: &Value, always: bool) {
        self.kept[Self::place(name)] = Kept {
            round: self.round,
            lasting: if always { self.lasting.now() } else { 0 },
            name,
            value: Slot::pack(*v),
            writes: self.writes,
        };
    }
}

/// Functions of a file, as bytes. Each is decoded when it is first used.
#[derive(Clone, Debug)]
pub struct CompiledFunctions {
    source: Arc<ModuleSource>,
    bytes: SharedBytes,
    /// Where each function ends after the table.
    table: Range<usize>,
}
type CachedCall = std::cell::RefCell<Option<(u64, crate::Pinned)>>;
#[derive(Clone, Debug)]
pub struct LoadedSet {
    set: CompiledFunctions,
    unit: u32,
    session: u64,
    functions: Rc<[OnceCell<Box<Loaded>>]>,
}
/// A function that was used.
#[derive(Debug)]
struct Loaded {
    /// Its code and that of the closures in it, itself last.
    protos: Range<u32>,
    bases: Bases,
    source: u32,
    call: CachedCall,
    /// Since the last [`HostCtx::forget_calls`].
    is_called: Cell<bool>,
    /// The code is let go of (`HostCtx::release_functions`), and decoded again for the next call.
    is_gone: Cell<bool>,
}
impl Loaded {
    fn entry(&self) -> usize {
        self.protos.end as usize - 1
    }
}

#[derive(Clone, Debug)]
pub struct ErrorInfo {
    pub name: String,
    pub message: String,
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub stack: String,
}

impl LoadedSet {
    /// How many functions have their code decoded.
    pub fn decoded(&self) -> usize {
        self.functions.iter().filter(|f| f.get().is_some_and(|f| !f.is_gone.get())).count()
    }
}

impl CompiledFunctions {
    #[cfg(test)]
    pub(crate) fn source(&self) -> &SourceText {
        &self.source.source.text
    }
    pub fn len(&self) -> usize {
        self.table.len() / 4
    }
    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes.to_vec()
    }
    /// Returns a smaller encoding for offline distribution when the source compresses.
    pub fn pack(bytes: &[u8]) -> Result<Option<Vec<u8>>, DecodeError> {
        module_bytes::pack_set(bytes)
    }
    /// Checks all of it, every function included.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let set = Self::read(&bytes.to_vec().into(), true, None)?;
        let text = SourceText::Owned((*set.source.source.text.read()).into());
        for i in 0..set.len() {
            for proto in &set.program_in(i, &text)?.0.protos {
                if let Some(sites) = proto.meta.sites.unread()
                    && module_bytes::decode_sites(sites)?.pos.expanded_len() != proto.code.len()
                {
                    return Err(DecodeError::new(
                        "Invalid function set: positions of other code.",
                    ));
                }
            }
        }
        Ok(set)
    }
    /// For bytes that the caller knows to be what `to_bytes` gave, of which nothing is copied. A function that is
    /// damaged all the same throws when it is first used.
    pub fn from_shared_bytes(bytes: &SharedBytes) -> Result<Self, DecodeError> {
        Self::read(bytes, false, None)
    }
    /// As for `from_shared_bytes`, with the installed source name for traces and relative imports.
    pub fn from_shared_bytes_at(bytes: &SharedBytes, url: &str) -> Result<Self, DecodeError> {
        Self::read(bytes, false, Some(url))
    }
    fn read(bytes: &SharedBytes, checksum: bool, url: Option<&str>) -> Result<Self, DecodeError> {
        let parts = module_bytes::decode_set(bytes, checksum)?;
        let part = |range| {
            bytes
                .part(range)
                .ok_or_else(|| DecodeError::new("Invalid function set."))
        };
        let name = part(parts.name)?;
        let bytes_of_source = part(parts.source)?;
        let text = match parts.inflated {
            Some(len) => {
                let text = SourceText::packed(bytes_of_source, len);
                if checksum && text.read().len() != len {
                    return Err(DecodeError::new("Invalid packed source."));
                }
                text
            }
            None => SourceText::Encoded(bytes_of_source),
        };
        let source = Arc::new(ModuleSource {
            name: url
                .unwrap_or_else(|| std::str::from_utf8(&name).unwrap_or_default())
                .into(),
            source: Arc::new(SourceCode {
                text,
                line_offset: 0,
                positions: None,
            }),
            typescript: false,
            source_stripped: false,
        });
        Ok(Self {
            source,
            bytes: bytes.clone(),
            table: parts.table,
        })
    }
    /// A function and its nested closures, with the entry last.
    fn program(&self, index: usize) -> Result<(Program, ModuleStrings), DecodeError> {
        self.program_in(index, &self.source.source.text)
    }
    fn program_in(&self, index: usize, text: &SourceText) -> Result<(Program, ModuleStrings), DecodeError> {
        let invalid = || DecodeError::new("Invalid function index");
        let bytes: &[u8] = &self.bytes;
        let ends = bytes[self.table.clone()].as_chunks().0;
        let end = u32::from_le_bytes(*ends.get(index).ok_or_else(invalid)?) as usize;
        let start = index
            .checked_sub(1)
            .map_or(0, |i| u32::from_le_bytes(ends[i]) as usize);
        let range = self.table.end + start..self.table.end + end;
        let code = self.bytes.part(range).ok_or_else(invalid)?;
        module_bytes::decode_function(&code, text)
    }
}

impl Vm {
    pub(crate) fn read_scope(&mut self, unit: u32, scope: u64, slot: u32, ty: bool) -> Res {
        let Some(host) = self
            .live
            .as_ref()
            .and_then(|live| crate::live_session::scope_host(live.live_id))
        else {
            return if ty {
                Ok(Value::Undef)
            } else {
                Err(self.reference_error("No scope host installed"))
            };
        };
        let span = self.host_span();
        let round = self.scope_values.round();
        let mut ctx = HostCtx::new(self, span);
        let r = if ty {
            Ok(host.scope_type_of(&mut ctx, unit, scope, slot).v())
        } else {
            let called = slot & CALLED_BIT != 0;
            host.scope_get(&mut ctx, unit, scope, slot & !CALLED_BIT, called)
                .map(|v| v.v())
                .map_err(|e| e.v())
        };
        let (vm, span) = ctx.into_parts();
        vm.end_host_span(span);
        // The collector doesn't look at what is kept: it all goes when a cycle starts, and none is kept while one marks.
        if let Ok(v) = &r
            && !vm.heap.marking
        {
            let on = vm.scope_values.on;
            if matches!(on, Value::Undef) {
                vm.scope_values.read(round, (scope, unit, slot), v);
            } else if matches!(vm.scope_values.resume(round), Keep::All | Keep::Always) {
                let slot = slot | ON_BIT;
                vm.scope_values.hold((scope, unit, slot), v, false);
                vm.scope_values.hold((scope, unit, slot ^ THIS_BITS), &on, false);
            }
        }
        r
    }

    /// Puts the value of a name on the stack, for a function that has one with its `this`, which is `true` then.
    #[inline(never)]
    pub(crate) fn read_scope_top(&mut self, unit: u32, scope: u64, slot: u32) -> Result<bool, Value> {
        let mut both = [Slot::UNDEF; 2];
        if self.scope_values.called(unit, scope, slot, &mut both) {
            self.stack.extend(both);
            return Ok(true);
        }
        let v = self.read_scope(unit, scope, slot, false);
        let on = std::mem::take(&mut self.scope_values.on);
        self.stack.push(Slot::pack(v?));
        // Each called name has the instruction for no `this` next.
        let is_on = !matches!(on, Value::Undef);
        if is_on {
            self.stack.push(Slot::pack(on));
        }
        Ok(is_on)
    }
    pub(crate) fn write_scope(
        &mut self,
        unit: u32,
        scope: u64,
        slot: u32,
        v: Value,
    ) -> Result<(), Value> {
        let Some(host) = self
            .live
            .as_ref()
            .and_then(|live| crate::live_session::scope_host(live.live_id))
        else {
            return Err(self.reference_error("No scope host installed"));
        };
        let span = self.host_span();
        let round = self.scope_values.round();
        let mut ctx = HostCtx::new(self, span);
        let r = host
            .scope_set(&mut ctx, unit, scope, slot, Val::of(v))
            .map_err(|e| e.v());
        let (vm, span) = ctx.into_parts();
        vm.end_host_span(span);
        vm.scope_values.wrote(round, (scope, unit, slot), Slot::pack(v));
        r
    }
    pub(crate) fn write_global_slot(&mut self, g: u32, v: Value) {
        let key = self.global_names[g as usize];
        if self.heap.marking {
            self.gc_shade_value(v)
        }
        self.global_map.insert(key, v);
        if let Some(Value::Obj(id)) = self
            .global_map
            .get(&self.atoms.intern_static("globalThis"))
            .copied()
        {
            self.define_marked(id, key, v);
        }
        self.mark_global_resolved(key);
        for (&k, slot) in self.global_names.iter().zip(self.globals.iter_mut()) {
            if k == key {
                *slot = v
            }
        }
    }
}

impl<'a> HostCtx<'a> {
    /// Tells from inside of [`ScopeHost::scope_get`], [`HostClass::get`](crate::HostClass::get),
    /// [`HostClass::get_index`](crate::HostClass::get_index) or
    /// [`HostClass::call_target`](crate::HostClass::call_target) that it changes nothing the VM read before. With
    /// `again`, the VM may use the value the first two return again until other host code runs. Entering the VM again
    /// takes it back.
    pub fn keep_scope_values(&mut self, again: bool) {
        self.vm_mut().scope_values.keep = if again { Keep::All } else { Keep::Earlier };
    }

    /// During `HostClass::call_target`, allow the VM to use this same answer
    /// for the same callable and receiver until another host operation can
    /// change it. As for `keep_scope_values`, reentry takes this back.
    pub fn keep_call_target(&mut self) {
        self.vm_mut().scope_values.keep = Keep::Target;
    }

    /// Tells from inside of [`HostClass::set`](crate::HostClass::set) or [`ScopeHost::scope_set`] that it did no more than
    /// store a value that is no object: the objects the VM read before are still the same.
    pub fn keep_scope_objects(&mut self) {
        self.vm_mut().scope_values.keep = Keep::Objects;
    }

    /// As [`Self::keep_scope_objects`], and a read would give the very value that was written.
    pub fn keep_written(&mut self) {
        self.vm_mut().scope_values.keep = Keep::Written;
    }

    /// Tells from inside of [`HostClass::get`](crate::HostClass::get) or [`ScopeHost::scope_get`] that the name gives the
    /// same object, or the host has none of it, until the host calls [`Lasting::end`], and from inside of
    /// [`HostClass::call_target`](crate::HostClass::call_target) that there is none until then. From inside of
    /// [`HostClass::convert`](crate::HostClass::convert) the same holds of what it gives for this object, if that is the
    /// object itself. Else as `keep_scope_values`.
    pub fn keep_always(&mut self) {
        self.vm_mut().scope_values.keep = Keep::Always;
    }

    /// Tells from inside of [`ScopeHost::scope_get`] that the function of a called name is called on `this`.
    pub fn call_on(&mut self, this: Val<'a>) {
        self.vm_mut().scope_values.on = this.v();
    }

    /// Tells from inside of any method of [`HostClass`](crate::HostClass) that of all the VM read before only properties of
    /// the host's objects can have changed, and none of those that a scope has names for. Else as `keep_scope_values`.
    pub fn keep_names(&mut self) {
        self.vm_mut().scope_values.keep = Keep::Names;
    }

    pub fn lasting(&self) -> Lasting {
        self.vm().scope_values.lasting.clone()
    }

    pub fn set_scope_host(&mut self, host: impl ScopeHost) -> Result<(), Val<'a>> {
        let Some(live) = self.vm().live.as_ref() else {
            return Err(self.type_error("Scopes require a LiveSession"));
        };
        crate::live_session::replace_scope(live.live_id, Rc::new(host));
        Ok(())
    }
    pub fn load_functions(
        &mut self,
        set: &CompiledFunctions,
        unit: u32,
    ) -> Result<LoadedSet, Val<'a>> {
        let Some(session) = self.vm().live.as_ref().map(|l| l.live_id) else {
            return Err(self.type_error("Functions require a LiveSession"));
        };
        Ok(LoadedSet {
            functions: (0..set.len()).map(|_| OnceCell::new()).collect(),
            session,
            unit,
            set: set.clone(),
        })
    }
    /// Loads the function at its first use.
    #[inline]
    fn loaded<'s>(&mut self, set: &'s LoadedSet, index: usize) -> Result<&'s Loaded, Val<'a>> {
        match set.functions.get(index) {
            Some(cell) => match cell.get() {
                Some(f) => {
                    f.is_called.set(true);
                    if f.is_gone.get() {
                        self.reload_function(set, index, f)?;
                    }
                    Ok(f)
                }
                None => self.load_function(set, index),
            },
            None => Err(self.type_error("Invalid function index")),
        }
    }
    #[cold]
    fn load_function<'s>(
        &mut self,
        set: &'s LoadedSet,
        index: usize,
    ) -> Result<&'s Loaded, Val<'a>> {
        if self.vm().live.as_ref().map(|l| l.live_id) != Some(set.session) {
            return Err(self.type_error("Function set belongs to another session"));
        }
        let (program, atoms) = match set.set.program(index) {
            Ok(m) => m,
            Err(e) => return Err(self.error(e.message())),
        };
        let count = program.protos.len() as u32;
        let (bases, source) = self
            .vm_mut()
            .load_program(std::borrow::Cow::Owned(program), &atoms, &set.set.source, set.unit)
            .map_err(Val::of)?;
        Ok(set.functions[index].get_or_init(|| {
            Box::new(Loaded {
                protos: bases.protos..bases.protos + count,
                bases,
                source,
                call: Default::default(),
                is_called: Cell::new(true),
                is_gone: Cell::new(false),
            })
        }))
    }
    #[cold]
    fn reload_function(&mut self, set: &LoadedSet, index: usize, f: &Loaded) -> Result<(), Val<'a>> {
        let again = set.set.program(index).ok().filter(|(p, _)| p.protos.len() == f.protos.len());
        let Some((program, atoms)) = again else {
            return Err(self.error("The code of a function changed"));
        };
        if !self.vm_mut().load_code_again(program, &atoms, f.source, f.bases, set.unit) {
            return Err(self.error("Module exceeds VM bytecode table capacity."));
        }
        f.is_gone.set(false);
        Ok(())
    }

    /// Lets go of the closures kept for functions that weren't called since the last time, or of `all`. After the next
    /// whole garbage collection [`Self::release_functions`] can give back their code.
    pub fn forget_calls(&mut self, set: &LoadedSet, all: bool) {
        for f in set.functions.iter().filter_map(OnceCell::get) {
            if !f.is_called.replace(false) || all {
                f.call.take();
            }
        }
    }

    /// Gives back the code no closure is left of. The next call of its function decodes it again.
    pub fn release_functions(&mut self, set: &LoadedSet) {
        let vm = self.vm_mut();
        let Some(live) = vm.live.as_mut().filter(|l| l.live_id == set.session) else { return };
        // These hold the functions that ran last.
        live.callback_proto = None;
        vm.spare_frames.clear();
        let gone = vm.native_proto.clone();
        for f in set.functions.iter().filter_map(OnceCell::get) {
            let protos = &mut vm.protos[f.protos.start as usize..f.protos.end as usize];
            // A closure needs its own code, and that of the closures it can make.
            let mut needed: Vec<_> =
                protos.iter().map(|p| !Arc::ptr_eq(p, &gone) && Arc::strong_count(p) > 1).collect();
            let mut next: Vec<_> = (0..protos.len()).filter(|&i| needed[i]).collect();
            while let Some(i) = next.pop() {
                for op in &*protos[i].code {
                    if let crate::bytecode::Op::Closure(c) = op
                        && let c = (c - f.protos.start) as usize
                        && !std::mem::replace(&mut needed[c], true)
                    {
                        next.push(c)
                    }
                }
            }
            for (p, _) in protos.iter_mut().zip(needed).filter(|(_, needed)| !needed) {
                p.clone_from(&gone);
                f.is_gone.set(true);
            }
        }
    }
    pub fn function_value(
        &mut self,
        set: &LoadedSet,
        index: usize,
        scope: u64,
    ) -> Result<Val<'a>, Val<'a>> {
        if self.vm().live.as_ref().map(|l| l.live_id) != Some(set.session) {
            return Err(self.type_error("Function set belongs to another session"));
        }
        let proto = self.loaded(set, index)?.entry();
        let vm = self.vm_mut();
        let proto = vm.protos[proto].clone();
        let id = vm.alloc_function(proto, vm.no_upvals.clone(), Slot::UNDEF, Slot::UNDEF, scope);
        if id == u32::MAX {
            return Err(Val::undefined());
        }
        Ok(Val::of(Value::Obj(id)))
    }
    /// How many frames of the program there are, for [`HostFrame::depth`].
    pub fn depth(&self) -> usize {
        self.vm().frames.len()
    }

    /// Leaves the functions of the file `f` is from out of every `stack`.
    pub fn hide_file_of(&mut self, f: Val<'a>) {
        let vm = self.vm_mut();
        if let Value::Obj(id) = f.v()
            && let crate::object::Kind::Closure(c) = &vm.heap[id as usize].kind
        {
            let source = c.proto.source();
            vm.live.as_mut().unwrap().hidden = Some(source);
        }
    }

    /// The file, line and column a function of a program is written at.
    pub fn function_place(&self, f: Val<'a>) -> Option<(String, u32, u32)> {
        let vm = self.vm();
        let Value::Obj(id) = f.v() else { return None };
        let crate::object::Kind::Closure(c) = &vm.heap[id as usize].kind else {
            return None;
        };
        let [start, _] = c.proto.meta.text?;
        let (file, code, line_offset, positions) = vm.source_info(c.proto.source());
        let (line, column) = crate::run::line_col_with_offset(&code, start, line_offset, positions);
        Some((file.to_string(), line, column))
    }

    /// The unit and scope the free names of the closure `f` are looked up in.
    pub fn closure_scope(&self, f: Val<'a>) -> Option<(u32, u64)> {
        use crate::bytecode::Op;
        let Value::Obj(id) = f.v() else { return None };
        let crate::object::Kind::Closure(c) = &self.vm().heap[id as usize].kind else {
            return None;
        };
        c.proto.code.iter().find_map(|op| match *op {
            Op::ScopeGet(_, unit) | Op::ScopeTypeof(_, unit) | Op::ScopeSet(_, unit) => Some((unit, c.scope)),
            _ => None,
        })
    }

    /// The function of `set` that the closure `f` is written in, unless that function keeps variables, `this`,
    /// `arguments` or a caught error, which its closures could reach besides their scope.
    pub fn bare_closure(&self, set: &LoadedSet, f: Val<'a>) -> Option<usize> {
        use crate::bytecode::Op;
        let vm = self.vm();
        let Value::Obj(id) = f.v() else { return None };
        let crate::object::Kind::Closure(c) = &vm.heap[id as usize].kind else {
            return None;
        };
        let protos = |f: &Loaded| &vm.protos[f.protos.start as usize..f.protos.end as usize];
        let index = set.functions.iter().position(|loaded| {
            loaded.get().is_some_and(|l| protos(l).iter().any(|p| std::sync::Arc::ptr_eq(p, &c.proto)))
        })?;
        let written_in = set.functions[index].get().filter(|f| !f.is_gone.get())?;
        let keeps = |op: &Op| {
            matches!(
                op,
                Op::NewCell(_)
                    | Op::This
                    | Op::SloppyThis
                    | Op::Arguments
                    | Op::ScriptArguments(_)
                    | Op::PushCatch(_)
                    | Op::DirectEval(..)
                    | Op::StrictEval(..)
            )
        };
        protos(written_in).iter().all(|p| !p.code.iter().any(keeps)).then_some(index)
    }

    /// Where the `skip`th program frame from the innermost is, as numbers that only another call of this can be
    /// compared with. What an error's `stack` says there, without the cost of its text.
    pub fn site(&self, skip: usize) -> Option<(u32, u32)> {
        self.vm().site_of_line(skip)
    }

    pub fn call_function(
        &mut self,
        set: &LoadedSet,
        index: usize,
        scope: u64,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> Result<Val<'a>, Val<'a>> {
        let f = self.cached_function(set, index, scope)?;
        self.call(f, this, args)
    }

    /// Like call_function for a caller that has no use for the result: the
    /// function may suspend, see [`HostCtx::call_detached`]. Also reports whether this invocation may have
    /// retained its scope. The flag is valid even when JS throws. A false
    /// result lets the host release a scope unique to this invocation.
    ///
    /// This tracks executed closure creation, including closures retained by
    /// side effects. A temporary closure, a named function with a self binding,
    /// or a suspendable entry conservatively counts as an escape.
    pub fn call_function_tracked(
        &mut self,
        set: &LoadedSet,
        index: usize,
        scope: u64,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> (Result<Val<'a>, Val<'a>>, bool) {
        let f = match self.cached_function(set, index, scope) {
            Ok(f) => f,
            Err(e) => return (Err(e), false),
        };
        let id = f.v().as_obj().expect("cached JS function");
        let vm = self.vm_mut();
        let suspendable = matches!(&vm.heap[id as usize].kind,
            crate::object::Kind::Closure(c) if c.proto.is_async || c.proto.is_generator);
        let tracker = &mut vm.live.as_mut().unwrap().tracked_entry;
        let outer = tracker.replace(id);
        let result = self.call_detached(f, this, args).map(|r| match r {
            crate::suspend::Detached::Ended(v) => v,
            crate::suspend::Detached::Waits(_) => Val::undefined(),
        });
        let tracker = &mut self.vm_mut().live.as_mut().unwrap().tracked_entry;
        let escaped = std::mem::replace(tracker, outer).is_none();
        (result, suspendable || escaped)
    }

    pub fn is_error(&self, v: Val<'a>) -> bool {
        matches!(v.v(), Value::Obj(id)
            if matches!(self.vm().heap[id as usize].kind, crate::object::Kind::Error(_)))
    }

    /// The closure used by call_function, with the same per-session and scope checks.
    #[inline]
    pub fn cached_function(
        &mut self,
        set: &LoadedSet,
        index: usize,
        scope: u64,
    ) -> Result<Val<'a>, Val<'a>> {
        let cell = &self.loaded(set, index)?.call;
        let hit = cell
            .borrow()
            .as_ref()
            .filter(|(s, _)| *s == scope)
            .and_then(|(_, pin)| self.get_root(pin.root()));
        let f = match hit {
            Some(f) => f,
            None => {
                let f = self.function_value(set, index, scope)?;
                if let Some(pin) = self.pin(f) {
                    cell.replace(Some((scope, pin)));
                }
                f
            }
        };
        Ok(f)
    }
    /// Line and UTF-16 column are one-based, or zero when no JS position exists.
    pub fn error_info(&mut self, error: Val<'a>) -> ErrorInfo {
        let vm = self.vm_mut();
        let v = error.v();
        let mut site = vm
            .thrown
            .as_deref()
            .filter(|(e, _)| crate::stack::same_value(e, &v))
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let mut stack = String::new();
        let (name, message) = if let Value::Obj(id) = v
            && let crate::object::Kind::Error(f) = &vm.heap[id as usize].kind
        {
            if let Some(f) = f
                && f.offset.is_some()
            {
                site.offset = f.offset;
                site.source = f.source;
                site.trace = f.trace.clone()
            }
            let key = vm.names.stack;
            let unread = vm.heap[id as usize].props.prop(key, &vm.shapes);
            let text = match unread {
                Some(p) if p.flags & crate::object::PENDING_STACK != 0 => vm.fix_stack(id, key),
                _ => vm.get_stack(id),
            };
            if let Value::Str(s) = text {
                stack = vm.text(s).to_owned()
            }
            crate::convert::error_parts(vm, id)
        } else {
            ("Error".into(), vm.quiet_string(&v))
        };
        let (file, code, lines, map) = vm.source_info(site.source);
        let mut file = file.to_string();
        let (mut line, mut column) = site
            .offset
            .map(|o| crate::run::line_col_with_offset(&code, o, lines, map))
            .unwrap_or_default();
        if stack.is_empty() {
            stack = format!("{name}: {message}{}", site.trace.unwrap_or_default())
        }
        if let Some(frame) = stack.lines().find_map(|s| s.strip_prefix("    at ")) {
            let frame = frame.strip_suffix(')').unwrap_or(frame);
            let mut named = false;
            for m in vm.module_sources() {
                if let Some((prefix, suffix)) = frame.rsplit_once(&*m.name)
                    && (prefix.is_empty() || prefix.ends_with(" ("))
                    && let Some((l, c)) = suffix.strip_prefix(':').and_then(|s| s.split_once(':'))
                    && let (Ok(l), Ok(c)) = (l.parse(), c.parse())
                {
                    file = m.name.to_string();
                    line = l;
                    column = c;
                    named = true;
                    break;
                }
            }
            // A file only the host has code of.
            let place = frame.rsplit_once(" (").map_or(frame, |(_, place)| place);
            if !named
                && let Some((rest, c)) = place.rsplit_once(':')
                && let Some((name, l)) = rest.rsplit_once(':')
                && let (Ok(l), Ok(c)) = (l.parse(), c.parse())
            {
                (file, line, column) = (name.to_owned(), l, c);
            }
        }
        if let Value::Obj(id) = v
            && let Some(place) = vm.live.as_ref().and_then(|l| l.error_places.get(&id))
        {
            (file, line, column) = place.clone();
        }
        ErrorInfo {
            name,
            message,
            file,
            line,
            column,
            stack,
        }
    }
}

#[cfg(feature = "compiler")]
pub use compile::*;
#[cfg(feature = "compiler")]
mod compile {
    use super::*;
    use crate::{
        Diagnostic, DiagnosticKind,
        bytecode::{FuncProto, Op, PosTable, Program, Tables, TemplateSite},
        run::{self, CompileError},
        strings::{Atom, ModuleStrings, Strings, Subset},
    };
    use rustc_hash::FxHashMap;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Resolution {
        Global,
        /// Below `1 << 29`.
        HostSlot(u32),
        Reject,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FunctionBody {
        Expression,
        Statements,
        Function,
    }

    /// Span is a UTF-8 byte range into the full original file. Statements omit the
    /// enclosing braces. Function accepts an entire arrow or function expression,
    /// including its own parameters and async/generator markers. Params otherwise
    /// contains the parameter list without parentheses.
    #[derive(Clone, Debug)]
    pub struct FunctionSpec<'a> {
        pub name: &'a str,
        pub params: &'a str,
        pub span: Range<usize>,
        pub body: FunctionBody,
        pub is_async: bool,
        pub is_generator: bool,
        pub sloppy: bool,
        /// Replacements within the span, by byte range of the original file, in order and
        /// not overlapping. Positions of the rest stay those of the original, and code in
        /// a replacement has the position of the range's start.
        pub edits: &'a [(Range<usize>, &'a str)],
    }
    impl<'a> FunctionSpec<'a> {
        pub fn expression(name: &'a str, span: Range<usize>) -> Self {
            Self {
                name,
                params: "",
                span,
                body: FunctionBody::Expression,
                is_async: false,
                is_generator: false,
                sloppy: true,
                edits: &[],
            }
        }
    }

    struct Part {
        start: usize,
        body: usize,
        /// Pieces of the body, from its start on: where each is in it, and the original range.
        pieces: Vec<(usize, Range<usize>)>,
        sloppy: bool,
    }
    impl Part {
        fn map(&self, at: u32) -> u32 {
            let at = (at as usize).saturating_sub(self.body);
            let i = self.pieces.partition_point(|p| p.0 <= at);
            let (from, span) = &self.pieces[i.saturating_sub(1)];
            (span.start + at.saturating_sub(*from).min(span.len())) as u32
        }
    }
    fn error(file: &str, source: &str, at: u32, message: String) -> Diagnostic {
        run::compile_diagnostic(
            source,
            Some(file),
            0,
            None,
            CompileError {
                kind: DiagnosticKind::ParseError,
                message,
                offset: Some(at),
            },
        )
    }

    /// Compile independent bindings in one pass. Each function's nested closures
    /// share its resolver index. The resolver runs on the calling thread.
    pub fn compile_functions(
        file: &str,
        source: &str,
        specs: &[FunctionSpec<'_>],
        resolver: impl Fn(usize, &str) -> Resolution,
    ) -> Result<CompiledFunctions, Vec<Diagnostic>> {
        compile_set(file, source, specs, resolver, None)
    }

    /// Compile a plain script. Call index zero once to obtain an object exposing
    /// live top-level bindings as properties, which can be assigned. Free names use resolver index zero.
    /// Assigning a binding named in `watched` through that object also sets the free name `replaced` to 1.
    /// `edits` are as in [`FunctionSpec`], each as long as what it replaces.
    pub fn compile_script(
        file: &str,
        source: &str,
        edits: &[(Range<usize>, &str)],
        sloppy: bool,
        (watched, replaced): (&[&str], &str),
        resolver: impl Fn(usize, &str) -> Resolution,
    ) -> Result<CompiledFunctions, Vec<Diagnostic>> {
        let mut text = std::borrow::Cow::Borrowed(source);
        for (range, new) in edits {
            text.to_mut().replace_range(range.clone(), new);
        }
        let exports = run::run_with_compile_stack(&text, false, run::RUN_STACK_BUDGET, || {
            if !text.trim().is_empty() {
                crate::compiler::compile_functions(&text, &mut Strings::fresh())?;
            }
            Ok::<_, CompileError>(crate::compiler::script_names(&text))
        })
        .and_then(|r| r)
        .map_err(|e| vec![run::compile_diagnostic(source, Some(file), 0, None, e)])?;
        let mut suffix = String::from("\nreturn {");
        for name in exports {
            // The setter's parameter must not hide the binding.
            let v = if name == "v" { "w" } else { "v" };
            let note = if watched.contains(&name.as_str()) {
                format!(";{replaced}=1")
            } else {
                String::new()
            };
            suffix.push_str(&format!(
                "get [{name:?}](){{return {name}}},set [{name:?}]({v}){{{name}={v}{note}}},"
            ));
        }
        suffix.push_str("};");
        let spec = FunctionSpec {
            body: FunctionBody::Statements,
            sloppy,
            edits,
            ..FunctionSpec::expression("", 0..source.len())
        };
        compile_set(file, source, &[spec], resolver, Some(&suffix))
    }

    fn compile_set(
        file: &str,
        source: &str,
        specs: &[FunctionSpec<'_>],
        resolver: impl Fn(usize, &str) -> Resolution,
        script: Option<&str>,
    ) -> Result<CompiledFunctions, Vec<Diagnostic>> {
        let mut code = String::from("return [");
        let mut parts = Vec::with_capacity(specs.len());
        for spec in specs {
            if source.get(spec.span.clone()).is_none() {
                return Err(vec![error(file, source, 0, "Invalid function span".into())]);
            };
            let start = code.len();
            code.push('(');
            if spec.body != FunctionBody::Function {
                if spec.is_async {
                    code.push_str("async ")
                }
                code.push_str("function");
                if spec.is_generator {
                    code.push('*')
                }
                code.push('(');
                code.push_str(spec.params);
                code.push_str("){");
                if spec.body == FunctionBody::Expression {
                    code.push_str("return (")
                }
            }
            let body = code.len();
            let mut pieces = Vec::with_capacity(1 + 2 * spec.edits.len());
            let mut from = spec.span.start;
            for (range, new) in spec.edits {
                let Some(kept) = source
                    .get(from..range.start)
                    .filter(|_| range.end <= spec.span.end)
                else {
                    return Err(vec![error(file, source, 0, "Invalid function edit".into())]);
                };
                pieces.push((code.len() - body, from..range.start));
                code.push_str(kept);
                pieces.push((code.len() - body, range.start..range.start));
                code.push_str(new);
                from = range.end;
            }
            pieces.push((code.len() - body, from..spec.span.end));
            let Some(rest) = source.get(from..spec.span.end) else {
                return Err(vec![error(file, source, 0, "Invalid function edit".into())]);
            };
            code.push_str(rest);
            code.push('\n');
            if let Some(s) = script {
                code.push_str(s)
            }
            match spec.body {
                FunctionBody::Expression => code.push_str(");}"),
                FunctionBody::Statements => code.push('}'),
                FunctionBody::Function => {}
            }
            code.push_str("),\n");
            parts.push(Part {
                start,
                body,
                pieces,
                sloppy: spec.sloppy,
            });
        }
        code.push_str("];");
        if code.len() >= u32::MAX as usize || source.len() >= u32::MAX as usize {
            return Err(vec![error(file, source, 0, "Document too large".into())]);
        }
        let map = |at: u32| {
            parts
                .get(
                    parts
                        .partition_point(|p| p.start <= at as usize)
                        .saturating_sub(1),
                )
                .map_or(0, |p| p.map(at))
        };
        let mut atoms = Strings::fresh();
        let mut program = run::run_with_compile_stack(&code, false, run::RUN_STACK_BUDGET, || {
            crate::compiler::compile_functions(&code, &mut atoms)
        })
        .and_then(|r| r)
        .map_err(|mut e| {
            e.offset = e.offset.map(map);
            vec![run::compile_diagnostic(source, Some(file), 0, None, e)]
        })?;
        let indices: Vec<_> = program.protos[0]
            .code
            .iter()
            .filter_map(|op| {
                if let Op::Closure(i) = *op {
                    Some(i as usize)
                } else {
                    None
                }
            })
            .collect();
        if indices.len() != specs.len() {
            return Err(vec![error(
                file,
                source,
                0,
                "Expected a function or arrow expression".into(),
            )]);
        }
        let mut diagnostics = Vec::new();
        let mut resolved = rustc_hash::FxHashMap::default();
        for (i, p) in program.protos.iter_mut().enumerate().skip(1) {
            let proto = Arc::make_mut(p);
            let meta = Arc::make_mut(&mut proto.meta);
            let index = indices.partition_point(|&end| end < i);
            let Some(part) = parts.get(index) else {
                return Err(vec![error(file, source, 0, "Unexpected function".into())]);
            };
            if indices[index] == i && !specs[index].name.is_empty() {
                proto.name = atoms.intern(specs[index].name)
            }
            let called = take_called(meta);
            for (pc, op) in Arc::make_mut(&mut proto.code).iter_mut().enumerate() {
                if !part.sloppy {
                    *op = match *op {
                        Op::SloppyThis => Op::This,
                        Op::DirectEval(n, u) => Op::StrictEval(n, u),
                        Op::ScriptArguments(_) => Op::ScriptArguments(false),
                        Op::MapArgument(..) => Op::Nop,
                        other => other,
                    };
                }
                let (Op::GetGlobal(g)
                | Op::StoreGlobal(g)
                | Op::StoreSloppy(g)
                | Op::TypeofGlobal(g)) = *op
                else {
                    continue;
                };
                let name = atoms.text(program.globals[g as usize]);
                let resolution = *resolved
                    .entry((index, g))
                    .or_insert_with(|| resolver(index, name));
                match resolution {
                    Resolution::Global => {
                        if !part.sloppy && matches!(op, Op::StoreSloppy(_)) {
                            *op = Op::StoreGlobal(g)
                        }
                    }
                    Resolution::Reject => diagnostics.push(error(
                        file,
                        source,
                        part.map(meta.sites.get().pos.get(pc).copied().unwrap_or(0)),
                        format!("Unknown identifier '{name}'."),
                    )),
                    Resolution::HostSlot(slot) => {
                        *op = match op {
                            Op::GetGlobal(_) if called.contains(&(pc as u32)) => Op::ScopeGet(slot | CALLED_BIT, 0),
                            Op::GetGlobal(_) => Op::ScopeGet(slot, 0),
                            Op::StoreGlobal(_) | Op::StoreSloppy(_) => Op::ScopeSet(slot, 0),
                            _ => Op::ScopeTypeof(slot, 0),
                        }
                    }
                }
            }
            let translate = |at| part.map(at);
            let sites = meta.sites.make_mut();
            sites.pos.translate(translate);
            for (_, site) in &mut sites.members {
                *site = site.map(translate)
            }
            meta.text = meta.text.map(|t| t.map(translate));
        }
        for (i, p) in program.protos.iter_mut().enumerate().skip(1) {
            if !p
                .code
                .iter()
                .any(|op| matches!(op, Op::DirectEval(..) | Op::StrictEval(..)))
            {
                continue;
            }
            let index = indices.partition_point(|&end| end < i);
            let mut host_names = Vec::new();
            for (&(owner, g), res) in &resolved {
                if owner == index
                    && let Resolution::HostSlot(slot) = res
                {
                    host_names.push((*slot, program.globals[g as usize]));
                }
            }
            host_names.sort_unstable();
            if !host_names.is_empty() {
                let p = Arc::make_mut(p);
                let mut code = p.code.to_vec();
                let last = code.len() - 1;
                code.splice(
                    last..last,
                    host_names
                        .into_iter()
                        .map(|(slot, name)| Op::EvalHost(slot, name)),
                );
                p.code = code.into();
                let meta = Arc::make_mut(&mut p.meta);
                let sites = meta.sites.make_mut();
                let mut positions: Vec<_> = sites.pos.iter().collect();
                let terminal = positions[last];
                positions.resize(p.code.len(), terminal);
                sites.pos = PosTable::from_dense(positions);
            }
        }
        if !diagnostics.is_empty() {
            return Err(diagnostics);
        }
        // Each function gets a program of its own. The closures in it come right before it.
        // The ranges are disjoint. Move their code into the encoder one function
        // at a time so rebasing never needs another copy of the document.
        let mut protos = std::mem::take(&mut program.protos).into_iter().skip(1);
        let mut first = 1;
        let functions = indices.into_iter().map(|last| {
            let count = (last + 1).checked_sub(first)?;
            let start = first;
            first = last + 1;
            Extract::take(&program, &atoms, start, protos.by_ref().take(count))
        });
        let bytes = module_bytes::encode_set(file, source, functions)
            .ok_or_else(|| vec![error(file, source, 0, "Document too large".into())])?;
        CompiledFunctions::read(&bytes.into(), false, None)
            .map_err(|e| vec![error(file, source, 0, e.to_string())])
    }

    /// Some functions of a program with only what they use of its tables.
    struct Extract<'a> {
        from: &'a Program,
        first: u32,
        strings: Subset<'a>,
        program: Program,
        constants: FxHashMap<u32, u32>,
        globals: FxHashMap<u32, u32>,
        templates: FxHashMap<u32, u32>,
    }

    impl Extract<'_> {
        fn take(
            from: &Program,
            strings: &Strings,
            first: usize,
            protos: impl ExactSizeIterator<Item = Arc<FuncProto>>,
        ) -> Option<(Program, ModuleStrings)> {
            let mut to = Extract {
                from,
                first: first as u32,
                strings: Subset::new(strings),
                program: Program {
                    protos: Vec::with_capacity(protos.len()),
                    consts: Vec::new(),
                    bigints: Vec::new(),
                    globals: Vec::new(),
                    templates: Vec::new(),
                    names_constructor: from.names_constructor,
                },
                constants: FxHashMap::default(),
                globals: FxHashMap::default(),
                templates: FxHashMap::default(),
            };
            for mut owned in protos {
                let proto = Arc::make_mut(&mut owned);
                proto.name = to.strings.atom(proto.name);
                for op in Arc::make_mut(&mut proto.code) {
                    if !crate::bytecode::rebase_op(op, &mut to) {
                        return None;
                    }
                }
                to.program.protos.push(owned);
            }
            Some((to.program, to.strings.finish()))
        }

        fn value(strings: &mut Subset, v: Value) -> Value {
            match v {
                Value::Str(id) => Value::Str(strings.string(id)),
                v => v,
            }
        }
    }

    impl Tables for Extract<'_> {
        fn proto(&mut self, i: u32) -> Option<u32> {
            i.checked_sub(self.first)
        }
        fn constant(&mut self, i: u32) -> Option<u32> {
            if let Some(&known) = self.constants.get(&i) {
                return Some(known);
            }
            let new = self.program.consts.len() as u32;
            let v = Self::value(&mut self.strings, self.from.consts.get(i as usize)?.get());
            self.program.consts.push(Slot::pack(v));
            if let Ok(at) = self.from.bigints.binary_search_by_key(&i, |b| b.0) {
                self.program
                    .bigints
                    .push((new, self.from.bigints[at].1.clone()));
            }
            self.constants.insert(i, new);
            Some(new)
        }
        fn global(&mut self, i: u32) -> Option<u32> {
            if let Some(&known) = self.globals.get(&i) {
                return Some(known);
            }
            let new = self.program.globals.len() as u32;
            let name = self.strings.atom(*self.from.globals.get(i as usize)?);
            self.program.globals.push(name);
            self.globals.insert(i, new);
            Some(new)
        }
        fn template(&mut self, i: u32) -> Option<u32> {
            if let Some(&known) = self.templates.get(&i) {
                return Some(known);
            }
            let new = self.program.templates.len() as u32;
            let site = self.from.templates.get(i as usize)?;
            let strings = &mut self.strings;
            let mut own = |v: &Value| Self::value(strings, *v);
            let cooked = site.cooked.iter().map(|v| v.as_ref().map(&mut own));
            let cooked = cooked.collect();
            let raw = site.raw.iter().map(&mut own).collect();
            self.program.templates.push(TemplateSite { cooked, raw });
            self.templates.insert(i, new);
            Some(new)
        }
        fn atom(&mut self, a: Atom) -> Atom {
            self.strings.atom(a)
        }
    }
}

impl Vm {
    pub(crate) fn configure_global(&mut self, config: Option<&crate::GlobalObject>) {
        let Some(c) = config else { return };
        let key = self.atoms.intern(&c.name);
        let value = crate::convert::from_data(self, &crate::Data::Object(c.properties.clone()));
        self.global_map.insert(key, value);
        if let Value::Obj(id) = value {
            self.custom_global = Some((
                id,
                c.undeclared_assignment == crate::UndeclaredAssignment::Create,
            ));
            self.resolve_global_slots(0);
        }
    }
    #[inline]
    pub(crate) fn read_global_slot(&mut self, g: u32) -> Value {
        let v = self.globals[g as usize];
        if !matches!(v, Value::Uninit) {
            return v;
        }
        let key = self.global_names[g as usize];
        let obj = self.custom_global.map(|p| p.0).or_else(|| {
            self.atoms
                .lookup("globalThis")
                .and_then(|k| self.global_map.get(&k)?.as_obj())
        });
        if let Some(id) = obj
            && self.has_own(id, key)
        {
            return self.get_obj(id, key);
        }
        v
    }
}
