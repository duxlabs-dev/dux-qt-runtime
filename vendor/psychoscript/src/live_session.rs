//! Single-thread live sessions ([`LiveSession`]): a live VM entered directly from Rust closures
//! with zero JS trampoline overhead, GC-tracked pinned [`Root`] handles, GC-reclaimed single-thread
//! closures ([`HostCtx::local_fn`]), and typed thread-local host state ([`LiveSession::set_data`] /
//! [`HostCtx::with_data`]).
//!
//! Unlike the durable, `Send` [`Session`](crate::Session), a `LiveSession` is `!Send + !Sync` and
//! cannot be snapshotted. Its non-`Send` closures and host data live in a thread-local table keyed
//! by a unique non-zero `live_id`, keeping [`Vm`] itself `Send` and adding zero overhead to normal
//! [`Runtime::execute`](crate::Runtime::execute) or durable [`Session`](crate::Session) runs.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use rustc_hash::FxHashMap;

use crate::host::{Callee, FnEntry};
use crate::program::Program;
use crate::time::Instant;
use crate::value::{Id, Slot, Value};
use crate::vm::Vm;
use crate::{
    Args, Code, CompiledModule, Diagnostic, HostCtx, Limits, Outcome, ProgramOptions, Runtime, Val,
};

static NEXT_LIVE_ID: AtomicU64 = AtomicU64::new(1);

fn next_live_id() -> u64 {
    loop {
        let id = NEXT_LIVE_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Advances a non-zero slot generation by 1, returning `(next, wrapped)` where `wrapped` is
/// `true` when `u32::MAX` wrapped back to `1`.
#[inline]
fn next_gen(g: u32) -> (u32, bool) {
    let n = g.wrapping_add(1);
    if n == 0 { (1, true) } else { (n, false) }
}

// ---------- thread-local store for non-Send closures & typed data ----------

pub(crate) type LocalFn =
    dyn for<'a> Fn(&mut HostCtx<'a>, Args<'a>) -> Result<Val<'a>, Val<'a>> + 'static;

struct LocalFnSlot {
    /// Generation of this slot (starts at 1, skips 0 on wrap).
    generation: u32,
    func: Option<Rc<LocalFn>>,
}

pub(crate) fn install_host_class(live: u64, class: Rc<dyn crate::HostClass>) {
    get_live_store(live)
        .unwrap()
        .borrow_mut()
        .classes
        .push(class);
}

#[inline]
pub(crate) fn host_class(live: u64, index: usize) -> Option<Rc<dyn crate::HostClass>> {
    LIVE_STORES
        .try_with(|cell| {
            let stores = cell.borrow();
            let store = find_live_store(&stores, live)?;
            store.borrow().classes.get(index).cloned()
        })
        .ok()
        .flatten()
}

#[inline]
pub(crate) fn scope_host(id: u64) -> Option<Rc<dyn crate::ScopeHost>> {
    LIVE_STORES.with(|cell| {
        let stores = cell.borrow();
        find_live_store(&stores, id)?.borrow().scope.clone()
    })
}
pub(crate) fn replace_scope(id: u64, host: Rc<dyn crate::ScopeHost>) {
    let store = get_live_store(id).unwrap();
    let old = store.borrow_mut().scope.replace(host);
    drop(old)
}

struct LiveStore {
    scope: Option<Rc<dyn crate::ScopeHost>>,
    classes: Vec<Rc<dyn crate::HostClass>>,
    /// Minimum generation assigned to newly pushed slots after tail truncation (ABA guard).
    min_gen: u32,
    /// Set once any slot generation wraps `u32::MAX -> 1`; disables tail truncation so slots
    /// keep their full per-slot `2^32 - 1` wrap distance.
    gen_wrapped: bool,
    fns: Vec<LocalFnSlot>,
    fn_free: Vec<u32>,
    data: FxHashMap<TypeId, Box<dyn Any>>,
    releases: Rc<Releases>,
}

impl Default for LiveStore {
    fn default() -> Self {
        Self {
            min_gen: 1,
            gen_wrapped: false,
            classes: Vec::new(),
            scope: None,
            fns: Vec::new(),
            fn_free: Vec::new(),
            data: FxHashMap::default(),
            releases: Rc::default(),
        }
    }
}

impl LiveStore {
    fn needs_fns_tail_trim(&self) -> bool {
        !self.gen_wrapped
            && matches!(self.fns.last(), Some(s) if s.func.is_none() && s.generation > 1)
    }

    fn trim_fns_tail(&mut self) -> usize {
        if self.gen_wrapped {
            return 0;
        }
        let before = self.fns.len();
        while let Some(slot) = self.fns.last()
            && slot.func.is_none()
            && slot.generation > 1
        {
            self.min_gen = self.min_gen.max(slot.generation);
            self.fns.pop();
        }
        let after = self.fns.len();
        if after < before {
            self.fn_free.retain(|&idx| (idx as usize) < after);
        }
        before - after
    }
}

struct LiveStores {
    /// 1-entry cache for the most recently accessed `LiveSession` on this thread.
    last: Option<(u64, Rc<RefCell<LiveStore>>)>,
    map: FxHashMap<u64, Rc<RefCell<LiveStore>>>,
}

thread_local! {
    static LIVE_STORES: RefCell<LiveStores> = const {
        RefCell::new(LiveStores { last: None, map: FxHashMap::with_hasher(rustc_hash::FxBuildHasher) })
    };
}

/// Makes what this thread has for its sessions, which takes the loader's lock.
pub(crate) fn ready() {
    LIVE_STORES.with(|_| ());
}

fn register_live_store(live_id: u64) {
    let store = Rc::new(RefCell::new(LiveStore::default()));
    let prev = LIVE_STORES
        .try_with(|cell| {
            let mut stores = cell.borrow_mut();
            stores.map.insert(live_id, store.clone());
            stores.last.replace((live_id, store))
        })
        .ok()
        .flatten();
    drop(prev);
}

fn unregister_live_store(live_id: u64) {
    let removed = LIVE_STORES
        .try_with(|cell| {
            let mut stores = cell.borrow_mut();
            let cached = stores
                .last
                .take_if(|(id, _)| *id == live_id)
                .map(|(_, s)| s);
            let from_map = stores.map.remove(&live_id);
            (cached, from_map)
        })
        .ok();
    if let Some((cached, from_map)) = &removed
        && let Some(store) = from_map.as_ref().or(cached.as_ref())
    {
        store.borrow().releases.closed.set(true);
    }
    // Drop the store (and all captured closures / typed host data) OUTSIDE the TLS RefCell borrow.
    drop(removed);
}

fn get_live_store(live_id: u64) -> Option<Rc<RefCell<LiveStore>>> {
    let (found, prev) = LIVE_STORES
        .try_with(|cell| {
            {
                let stores = cell.borrow();
                if let Some((cached_id, store)) = &stores.last
                    && *cached_id == live_id
                {
                    return (Some(store.clone()), None);
                }
            }
            let mut stores = cell.borrow_mut();
            let store = stores.map.get(&live_id).cloned();
            let prev = store
                .as_ref()
                .and_then(|s| stores.last.replace((live_id, s.clone())));
            (store, prev)
        })
        .ok()?;
    drop(prev);
    found
}

fn insert_local_fn(live_id: u64, func: Rc<LocalFn>) -> Option<(u32, u32)> {
    let store = get_live_store(live_id)?;
    let mut s = store.borrow_mut();
    if let Some(slot) = s.fn_free.pop() {
        let entry = &mut s.fns[slot as usize];
        entry.func = Some(func);
        return Some((slot, entry.generation));
    }
    let slot = u32::try_from(s.fns.len()).ok()?;
    let generation = s.min_gen;
    s.fns.push(LocalFnSlot {
        generation,
        func: Some(func),
    });
    Some((slot, generation))
}

fn lookup_local_fn(live_id: u64, slot: u32, generation: u32) -> Option<Rc<LocalFn>> {
    if generation == 0 {
        return None;
    }
    let (found, prev) = LIVE_STORES
        .try_with(|cell| {
            // Fast path: 1-entry cache hit without hashing or cloning the store Rc.
            {
                let stores = cell.borrow();
                if let Some((cached_id, store)) = &stores.last
                    && *cached_id == live_id
                {
                    let s = store.borrow();
                    let func = s
                        .fns
                        .get(slot as usize)
                        .filter(|e| e.generation == generation)
                        .and_then(|e| e.func.clone());
                    return (func, None);
                }
            }
            let mut stores = cell.borrow_mut();
            let Some(store) = stores.map.get(&live_id).cloned() else {
                return (None, None);
            };
            let func = {
                let s = store.borrow();
                s.fns
                    .get(slot as usize)
                    .filter(|e| e.generation == generation)
                    .and_then(|e| e.func.clone())
            };
            let prev = stores.last.replace((live_id, store));
            (func, prev)
        })
        .ok()?;
    drop(prev);
    found
}

/// Releases reclaimed local closures from `LIVE_STORES` after GC sweeps their JS function objects.
/// Drops all freed `Rc<LocalFn>` values outside every `RefCell` borrow.
pub(crate) fn reclaim_local_fns(reclaimed: &[(u64, u32, u32)]) {
    if reclaimed.is_empty() {
        return;
    }
    let mut to_drop: Vec<Rc<LocalFn>> = Vec::with_capacity(reclaimed.len());
    for &(live_id, slot, generation) in reclaimed {
        let Some(store) = get_live_store(live_id) else {
            continue;
        };
        let mut s = store.borrow_mut();
        if let Some(entry) = s.fns.get_mut(slot as usize)
            && entry.generation == generation
            && let Some(func) = entry.func.take()
        {
            let (next, wrapped) = next_gen(entry.generation);
            entry.generation = next;
            if wrapped {
                s.gen_wrapped = true;
            }
            s.fn_free.push(slot);
            to_drop.push(func);
        }
    }
    // Dropped outside all RefCell borrows so Drop impls may safely re-enter `LIVE_STORES`.
    drop(to_drop);
}

/// Invokes a single-thread `local_fn` registered in `LIVE_STORES`.
pub(crate) fn call_local(
    vm: &mut Vm,
    live_id: u64,
    slot: u32,
    generation: u32,
    this: Value,
    args: &[Value],
    label: Option<String>,
) -> crate::vm::Res {
    if !vm.live.as_deref().is_some_and(|l| l.live_id == live_id) {
        return Err(vm.type_error("Local host function does not belong to this LiveSession."));
    }
    let Some(func) = lookup_local_fn(live_id, slot, generation) else {
        return Err(vm.type_error("Local host function has been reclaimed."));
    };
    let watched = label.is_some();
    if let Some(label) = label {
        let call = vm.host.next_call();
        vm.host.enter_sync(call, label);
    }
    let span = vm.host_span();
    let mut ctx = HostCtx::new(vm, span);
    let r = (func)(&mut ctx, Args::new(this, args));
    let (vm, span) = ctx.into_parts();
    vm.end_host_span(span);
    if watched {
        vm.host.leave_sync();
    }
    r.map(|v| v.v()).map_err(|e| e.v())
}

fn store_set_data<T: 'static>(live_id: u64, val: T) {
    let Some(store) = get_live_store(live_id) else {
        return;
    };
    let old = store
        .borrow_mut()
        .data
        .insert(TypeId::of::<T>(), Box::new(val));
    // Drop any previous value outside the RefCell borrow.
    drop(old);
}

fn store_with_data<T: 'static, R>(live_id: u64, f: impl FnOnce(&T) -> R) -> Option<R> {
    let store = get_live_store(live_id)?;
    let borrow = store.borrow();
    let any = borrow.data.get(&TypeId::of::<T>())?;
    let val = any.downcast_ref::<T>()?;
    Some(f(val))
}

fn store_with_data_mut<T: 'static, R>(live_id: u64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
    let store = get_live_store(live_id)?;
    let mut borrow = store.borrow_mut();
    let any = borrow.data.get_mut(&TypeId::of::<T>())?;
    let val = any.downcast_mut::<T>()?;
    Some(f(val))
}

/// Heap bytes owned by the thread-local `LiveStore` for `live_id` (local closures and typed data).
pub(crate) fn live_store_bytes(live_id: u64) -> usize {
    LIVE_STORES
        .try_with(|cell| {
            let Ok(stores) = cell.try_borrow() else {
                return 0;
            };
            let store = stores
                .last
                .as_ref()
                .filter(|(id, _)| *id == live_id)
                .map(|(_, s)| s)
                .or_else(|| stores.map.get(&live_id));
            let Some(store) = store else {
                return 0;
            };
            let Ok(s) = store.try_borrow() else {
                return 0;
            };
            let mut bytes = crate::mem_stats::arc_overhead()
                .saturating_add(std::mem::size_of::<RefCell<LiveStore>>())
                .saturating_add(crate::mem_stats::vec_bytes(&s.classes))
                .saturating_add(crate::mem_stats::vec_bytes(&s.fns))
                .saturating_add(crate::mem_stats::vec_bytes(&s.fn_free))
                .saturating_add(
                    crate::mem_stats::hash_table_bytes::<(TypeId, Box<dyn Any>)>(s.data.capacity()),
                );
            for c in &s.classes {
                bytes = bytes
                    .saturating_add(crate::mem_stats::arc_overhead() + std::mem::size_of_val(&**c));
            }
            for slot in &s.fns {
                if let Some(func) = &slot.func {
                    bytes = bytes
                        .saturating_add(crate::mem_stats::arc_overhead())
                        .saturating_add(std::mem::size_of_val(&**func));
                }
            }
            for val in s.data.values() {
                bytes = bytes.saturating_add(std::mem::size_of_val(&**val));
            }
            bytes
        })
        .unwrap_or(0)
}

#[inline]
fn find_live_store(stores: &LiveStores, live_id: u64) -> Option<&Rc<RefCell<LiveStore>>> {
    if let Some((cached_id, store)) = &stores.last
        && *cached_id == live_id
    {
        return Some(store);
    }
    stores.map.get(&live_id)
}

pub(crate) fn needs_live_store_trim(live_id: u64, floor: usize, trim_tail: bool) -> bool {
    LIVE_STORES
        .try_with(|cell| {
            let Ok(stores) = cell.try_borrow() else {
                return false;
            };
            let Some(store) = find_live_store(&stores, live_id) else {
                return false;
            };
            let Ok(s) = store.try_borrow() else {
                return false;
            };
            (trim_tail && s.needs_fns_tail_trim())
                || crate::collector::should_shrink_vec(&s.fns, floor)
                || crate::collector::should_shrink_vec(&s.fn_free, floor)
        })
        .unwrap_or(false)
}

pub(crate) fn try_trim_live_store_fns(
    live_id: u64,
    floor: usize,
    trim_tail: bool,
    work: &mut usize,
    budget: usize,
    shrunk: &mut bool,
) -> bool {
    LIVE_STORES
        .try_with(|cell| {
            let Ok(stores) = cell.try_borrow() else {
                return true;
            };
            let Some(store) = find_live_store(&stores, live_id) else {
                return true;
            };
            let Ok(mut s) = store.try_borrow_mut() else {
                return true;
            };
            if trim_tail {
                *work = work.saturating_add(s.trim_fns_tail());
            }
            crate::collector::try_shrink_vec(&mut s.fns, floor, work, budget, shrunk)
        })
        .unwrap_or(true)
}

pub(crate) fn try_trim_live_store_fn_free(
    live_id: u64,
    floor: usize,
    work: &mut usize,
    budget: usize,
    shrunk: &mut bool,
) -> bool {
    LIVE_STORES
        .try_with(|cell| {
            let Ok(stores) = cell.try_borrow() else {
                return true;
            };
            let Some(store) = find_live_store(&stores, live_id) else {
                return true;
            };
            let Ok(mut s) = store.try_borrow_mut() else {
                return true;
            };
            crate::collector::try_shrink_vec(&mut s.fn_free, floor, work, budget, shrunk)
        })
        .unwrap_or(true)
}

pub(crate) fn trim_live_store_direct(live_id: u64, floor: usize) {
    let _ = LIVE_STORES.try_with(|cell| {
        let Ok(stores) = cell.try_borrow() else {
            return;
        };
        let Some(store) = find_live_store(&stores, live_id) else {
            return;
        };
        let Ok(mut s) = store.try_borrow_mut() else {
            return;
        };
        s.trim_fns_tail();
        if crate::collector::should_shrink_vec(&s.fns, floor) {
            let target = crate::collector::shrink_vec_target(s.fns.len(), floor);
            s.fns.shrink_to(target);
        }
        if crate::collector::should_shrink_vec(&s.fn_free, floor) {
            let target = crate::collector::shrink_vec_target(s.fn_free.len(), floor);
            s.fn_free.shrink_to(target);
        }
    });
}

#[cfg(all(test, feature = "compiler"))]
pub(crate) fn live_store_caps(live_id: u64) -> (usize, usize, usize) {
    LIVE_STORES
        .try_with(|cell| {
            let Ok(stores) = cell.try_borrow() else {
                return (0, 0, 0);
            };
            let Some(store) = find_live_store(&stores, live_id) else {
                return (0, 0, 0);
            };
            let Ok(s) = store.try_borrow() else {
                return (0, 0, 0);
            };
            (s.fns.len(), s.fns.capacity(), s.fn_free.capacity())
        })
        .unwrap_or((0, 0, 0))
}

// ---------- VM-side cold tables (Send, boxed on Vm) ----------

/// A pinned handle to a JavaScript value held by a [`LiveSession`].
///
/// The referenced value stays alive across garbage collection cycles until unpinned via
/// [`LiveSession::unroot`] or [`HostCtx::unroot`]. Stale roots and roots from another session
/// safely resolve to `None` in [`HostCtx::get_root`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Root {
    live_id: u64,
    slot: u32,
    generation: u32,
}

/// What the host let go of since the VM last looked. Pins and waits stay on the session's thread, and so does this
/// (`LiveStore`): the VM itself is `Send`.
#[derive(Default, Debug)]
pub(crate) struct Releases {
    roots: RefCell<Vec<Root>>,
    kept: RefCell<Vec<(u32, u32)>>,
    waits: RefCell<Vec<u64>>,
    closed: std::cell::Cell<bool>,
}

/// So many released roots wait for the next pin at most: a long call reuses their slots.
const RELEASES_HELD: usize = 32;

/// `f` with the release queue of a session of this thread.
fn with_releases<R>(live_id: u64, f: impl FnOnce(&Rc<Releases>) -> R) -> Option<R> {
    LIVE_STORES
        .try_with(|cell| {
            let stores = cell.borrow();
            let store = find_live_store(&stores, live_id)?.try_borrow().ok()?;
            Some(f(&store.releases))
        })
        .ok()
        .flatten()
}

/// A script that waits for the outcome of a host call it made, see [`HostCtx::suspend`]. Without it the script never
/// goes on: its frames are let go.
#[derive(Debug)]
pub struct Waiting {
    pub(crate) id: u64,
    pub(crate) live_id: u64,
    queue: Option<Rc<Releases>>,
}
impl Waiting {
    pub(crate) fn new(live: &mut LiveRoots, id: u64) -> Self {
        let live_id = live.live_id;
        Self {
            id,
            live_id,
            queue: with_releases(live_id, Rc::clone),
        }
    }
}
impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.as_ref().filter(|q| !q.closed.get()) {
            queue.waits.borrow_mut().push(self.id);
        }
    }
}

#[derive(Debug)]
struct Pin {
    root: Root,
    /// The heap object, whose number nothing else gets while this holds it.
    object: Option<Id>,
    host: bool,
    queue: Rc<Releases>,
}
impl Drop for Pin {
    fn drop(&mut self) {
        if !self.queue.closed.get() {
            self.queue.roots.borrow_mut().push(self.root);
        }
    }
}

/// A shared root released after its last clone drops. The queue drains on entry, before GC, and when it gets long.
#[derive(Clone, Debug)]
pub struct Pinned(Rc<Pin>);
impl Pinned {
    pub fn root(&self) -> Root {
        self.0.root
    }

    /// Whether both hold the very same object. False for anything but objects.
    pub fn same_object(&self, other: &Self) -> bool {
        self.0.object.is_some()
            && self.0.object == other.0.object
            && self.0.root.live_id == other.0.root.live_id
    }

    /// Whether it holds an object of a [`HostClass`](crate::HostClass).
    pub fn is_host_object(&self) -> bool {
        self.0.host
    }
}

/// Keeps an object as long as another is reachable, see [`HostCtx::keep_while`]. Dropping it lets go.
#[derive(Debug)]
pub struct Hold {
    place: (u32, u32),
    queue: Rc<Releases>,
}
impl Drop for Hold {
    fn drop(&mut self) {
        if !self.queue.closed.get() {
            self.queue.kept.borrow_mut().push(self.place);
        }
    }
}

/// The place of one [`Hold`]: `object` lives while `by` does, or until it is let go of.
pub(crate) struct KeptSlot {
    by: Option<Id>,
    object: Id,
    generation: u32,
    used: bool,
}

/// What the host keeps by other objects. The collector goes through them as through the entries of a `WeakMap`.
#[derive(Default)]
pub(crate) struct KeptSlots {
    all: Vec<KeptSlot>,
    free: Vec<u32>,
    /// For a new place, as one that was there before may still be let go of.
    generation: u32,
}
impl KeptSlots {
    fn insert(&mut self, by: Option<Id>, object: Id) -> Option<(u32, u32)> {
        if let Some(at) = self.free.pop() {
            let slot = &mut self.all[at as usize];
            (slot.by, slot.object, slot.used) = (by, object, true);
            return Some((at, slot.generation));
        }
        let at = u32::try_from(self.all.len()).ok()?;
        let generation = self.generation;
        self.all.push(KeptSlot { by, object, generation, used: true });
        Some((at, generation))
    }

    /// Gives back the free places at the end. Between two cycles only.
    pub(crate) fn trim(&mut self) {
        let before = self.all.len();
        while let Some(last) = self.all.pop_if(|s| !s.used && s.generation < u32::MAX) {
            self.generation = self.generation.max(last.generation);
        }
        let now = self.all.len();
        if now < before {
            self.free.retain(|at| (*at as usize) < now);
        }
        if self.all.capacity() > 1024.max(now * 4) {
            self.all.shrink_to(now * 2);
            self.free.shrink_to(now * 2);
        }
    }

    /// Nothing once the collector took the place back.
    fn remove(&mut self, (at, generation): (u32, u32)) {
        if let Some(slot) = self.all.get_mut(at as usize).filter(|s| s.used && s.generation == generation) {
            slot.used = false;
            // A place is given out until its numbers are used up.
            if let Some(next) = generation.checked_add(1) {
                slot.generation = next;
                self.free.push(at);
            }
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.all.len()
    }

    pub(crate) fn range(&self, from: usize, to: usize) -> impl Iterator<Item = (Id, Id)> + '_ {
        let some = self.all.get(from..to).unwrap_or_default();
        some.iter().filter(|s| s.used).filter_map(|s| Some((s.by?, s.object)))
    }

    fn roots(&self) -> impl Iterator<Item = Slot> + '_ {
        let all = self.all.iter().filter(|s| s.used && s.by.is_none());
        all.map(|s| Slot::pack(Value::Obj(s.object)))
    }

    /// Takes back those in a range whose `by` goes.
    pub(crate) fn sweep(&mut self, from: usize, to: usize, lives: impl Fn(Id) -> bool) {
        for at in from..to.min(self.all.len()) {
            let slot = &self.all[at];
            if slot.used && slot.by.is_some_and(|by| !lives(by)) {
                self.remove((at as u32, slot.generation));
            }
        }
    }
}

impl Vm {
    pub(crate) fn drain_releases(&mut self) {
        let Some(live) = self.live.as_deref_mut() else {
            return;
        };
        let waits = with_releases(live.live_id, |queue| {
            live.release(queue);
            let mut waits = queue.waits.borrow_mut();
            if waits.is_empty() { Vec::new() } else { std::mem::take(&mut *waits) }
        });
        for id in waits.unwrap_or_default() {
            self.forget_wait(id);
        }
    }
}

scoped_tls_hkt::scoped_thread_local!(static mut BORROWED_VM: Vm);

/// Single-threaded owner. Its weak handles may be captured by host hooks.
pub struct SharedSession(Rc<RefCell<LiveSession>>);

#[derive(Clone)]
pub struct SessionHandle {
    session: std::rc::Weak<RefCell<LiveSession>>,
    id: u64,
}

impl LiveSession {
    pub fn shared(self) -> SharedSession {
        SharedSession(Rc::new(RefCell::new(self)))
    }
}
impl SharedSession {
    /// Configure between entries, before scheduling the first reaction.
    pub fn set_auto_drain_jobs(&self, enabled: bool) -> Result<(), Diagnostic> {
        self.with_session(|s| s.set_auto_drain_jobs(enabled))
    }

    /// Configure between entries.
    pub fn set_stack_budget(&self, bytes: usize) -> Result<(), Diagnostic> {
        self.with_session(|s| s.set_stack_budget(bytes))
    }

    /// Query between turns. An active session cannot be polled.
    pub fn has_jobs(&self) -> bool {
        self.0.try_borrow().is_ok_and(|s| s.has_jobs())
    }

    /// Runs at most one JS job. Returns false if busy, idle or failed.
    pub fn run_job(&self) -> bool {
        self.try_run_job().unwrap_or(false)
    }

    pub fn try_run_job(&self) -> Result<bool, Diagnostic> {
        self.0.try_borrow_mut().map_err(|_| busy())?.try_run_job()
    }

    pub fn handle(&self) -> SessionHandle {
        SessionHandle {
            id: self.0.borrow().live_id(),
            session: Rc::downgrade(&self.0),
        }
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut HostCtx<'_>) -> R) -> Result<R, Diagnostic> {
        self.0.try_borrow_mut().map_err(|_| busy())?.enter(f)
    }
    pub fn with_session<R>(&self, f: impl FnOnce(&mut LiveSession) -> R) -> Result<R, Diagnostic> {
        Ok(f(&mut *self.0.try_borrow_mut().map_err(|_| busy())?))
    }
}
fn busy() -> Diagnostic {
    crate::run::diagnostic(
        crate::DiagnosticKind::ExecutionFailure,
        "Active host context must lend the VM with with_reentry".into(),
    )
}
impl SessionHandle {
    /// See [`HostCtx::depth`]. Zero outside a hook for this session.
    pub fn depth(&self) -> usize {
        if !BORROWED_VM.is_set() {
            return 0;
        }
        BORROWED_VM.with(|vm| match &vm.live {
            Some(live) if live.live_id == self.id => vm.frames.len(),
            _ => 0,
        })
    }

    /// The scope given with the innermost function that runs above the first `depth` frames and has one: 0 stands for
    /// none. Nothing outside a hook for this session.
    pub fn running_scope(&self, depth: usize) -> Option<u64> {
        self.find_running_scope(depth, |scope| scope != 0)
    }

    /// The same of the innermost function whose scope `is` the one looked for.
    pub fn find_running_scope(&self, depth: usize, is: impl Fn(u64) -> bool) -> Option<u64> {
        if !BORROWED_VM.is_set() {
            return None;
        }
        BORROWED_VM.with(|vm| {
            vm.live.as_ref().filter(|live| live.live_id == self.id)?;
            let frames = vm.frames.get(depth..)?.iter().rev();
            let mut bytecode = frames.filter(|f| !matches!(f.kind, crate::vm::FrameKind::Native(..)));
            bytecode.find_map(|f| Some(vm.closure_scope(f.base)).filter(|scope| is(*scope)))
        })
    }

    /// Enters an idle session or reborrows the context lent by a host hook.
    pub fn with<R>(&self, f: impl FnOnce(&mut HostCtx<'_>) -> R) -> Result<R, Diagnostic> {
        // The usual case first: a hook of this session lent its VM, so the session is in use and not to be entered.
        let f = if BORROWED_VM.is_set() {
            let lent = BORROWED_VM.with(|vm| {
                if vm.live.as_ref().is_none_or(|l| l.live_id != self.id) {
                    return Err(f);
                }
                let span = vm.host_span();
                let mut ctx = HostCtx::new(vm, span);
                let r = f(&mut ctx);
                let (vm, span) = ctx.into_parts();
                vm.end_host_span(span);
                Ok(r)
            });
            match lent {
                Ok(r) => return Ok(r),
                Err(f) => f,
            }
        } else {
            f
        };
        let session = self.session.upgrade().ok_or_else(|| {
            crate::run::diagnostic(
                crate::DiagnosticKind::ExecutionFailure,
                "Session closed".into(),
            )
        })?;
        let mut session = session.try_borrow_mut().map_err(|_| busy())?;
        session.enter(f)
    }
}

/// A session to read from, without the bookkeeping of an entry: nothing can run or be made through it.
#[derive(Clone, Copy)]
pub struct Look<'v>(pub(crate) &'v Vm);

impl SessionHandle {
    /// Reads from an idle session, or from the one a host hook lent. `None` when it is busy or failed.
    pub fn look<R>(&self, f: impl FnOnce(Look<'_>) -> R) -> Option<R> {
        let f = if BORROWED_VM.is_set() {
            let lent = BORROWED_VM.with(|vm| match &vm.live {
                Some(live) if live.live_id == self.id => Ok(vm.fatal.is_none().then(|| f(Look(vm)))),
                _ => Err(f),
            });
            match lent {
                Ok(r) => return r,
                Err(f) => f,
            }
        } else {
            f
        };
        let session = self.session.upgrade()?;
        let session = session.try_borrow().ok()?;
        let vm = session.vm();
        vm.fatal.is_none().then(|| f(Look(vm)))
    }
}

impl Look<'_> {
    /// See [`HostCtx::original_string_method`].
    pub fn original_string_method(self, name: &str) -> bool {
        crate::builtins::string::original_method(self.0, name)
    }

    /// See [`HostCtx::replace_text`]. `None` also for an expression that wasn't compiled yet.
    pub fn replace_text(self, text: &str, pattern: &str, flags: &str, template: &str) -> Option<Option<String>> {
        if !self.original_string_method("replace") {
            return None;
        }
        crate::builtins::regexp::replace_text_again(self.0, text, pattern, flags, template)
    }
}

impl<'a> HostCtx<'a> {
    pub fn pin(&mut self, value: Val<'a>) -> Option<Pinned> {
        let vm = self.vm_mut();
        let live = vm.live.as_deref_mut()?;
        let queue = with_releases(live.live_id, |queue| {
            if queue.roots.borrow().len() >= RELEASES_HELD {
                live.release(queue);
            }
            queue.clone()
        })?;
        let root = self.root(value)?;
        let object = value.v().as_obj();
        let host = object.is_some_and(|id| {
            matches!(self.vm().heap[id as usize].kind, crate::object::Kind::HostObject(_))
        });
        Some(Pinned(Rc::new(Pin { root, object, host, queue })))
    }

    /// Has `pinned` hold another array or plain object from now on, as if it were dropped for another pin. Only if nobody
    /// shares it and it holds no object of a [`HostClass`](crate::HostClass), and `false` otherwise.
    pub fn repin(&mut self, pinned: &mut Pinned, value: Val<'a>) -> bool {
        use crate::object::Kind;
        let (Value::Obj(id), Some(pin)) = (value.v(), Rc::get_mut(&mut pinned.0)) else { return false };
        let vm = self.vm_mut();
        if pin.host
            || pin.object.is_none()
            || !matches!(vm.heap[id as usize].kind, Kind::Array(_) | Kind::Ordinary)
            || vm.gc_is_doomed(value.v())
        {
            return false;
        }
        if vm.heap.marking {
            vm.gc_shade_value(value.v());
        }
        let Some(live) = vm.live.as_deref_mut() else { return false };
        let is_held = live.get(pin.root).is_some();
        if is_held {
            live.pinned[pin.root.slot as usize].val = Slot::pack(value.v());
            live.roots_removed = true;
            pin.object = Some(id);
        }
        is_held
    }

    /// Keeps `value` as long as `by` is reachable, where both may lead to each other, or for good without `by`. It ends
    /// with what this gives: `None` unless both are objects.
    pub fn keep_while(&mut self, by: Option<Val<'a>>, value: Val<'a>) -> Option<Hold> {
        let Value::Obj(object) = value.v() else { return None };
        let by = match by.map(|by| by.v()) {
            None => None,
            Some(Value::Obj(by)) => Some(by),
            Some(_) => return None,
        };
        let vm = self.vm_mut();
        // A cycle that runs already may be past it.
        if vm.heap.marking {
            vm.gc_shade_value(value.v());
        }
        vm.heap.weak |= by.is_some();
        let live = vm.live.as_deref_mut()?;
        let queue = with_releases(live.live_id, |queue| {
            if queue.kept.borrow().len() >= RELEASES_HELD {
                live.release(queue);
            }
            queue.clone()
        })?;
        Some(Hold { place: live.kept.insert(by, object)?, queue })
    }
    /// Wrap the transition from a hook to native code that may need SessionHandle::with.
    /// The exclusive borrow prevents outstanding byte slices and strings from aliasing a nested VM call.
    pub fn with_reentry<R>(&mut self, f: impl FnOnce() -> R) -> R {
        BORROWED_VM.set(self.vm_mut(), f)
    }
}
struct RootSlot {
    /// Non-zero generation of this slot (starts at 1, skips 0 on wrap).
    generation: u32,
    /// Packed `Value`, or `Slot::TOMBSTONE` when freed.
    val: Slot,
}

const _: () = assert!(std::mem::size_of::<RootSlot>() <= 16);

/// Cold per-`LiveSession` root table stored in `Vm::live: Option<Box<LiveRoots>>`.
/// Remains `Send` so `Vm: Send` is preserved.
pub(crate) struct LiveRoots {
    auto_drain_jobs: bool,
    stack_budget: usize,
    pub(crate) tracked_entry: Option<u32>,
    /// The source whose functions no `stack` shows.
    pub(crate) hidden: Option<u32>,
    /// See [`HostCtx::own_dates`].
    pub(crate) date_owners: Option<Root>,
    pub(crate) callback_proto: Option<std::sync::Arc<crate::bytecode::FuncProto>>,
    pub(crate) error_sites: FxHashMap<Id, (u32, u32)>,
    /// The errors made in functions of the host's: the file, line and column.
    pub(crate) error_places: FxHashMap<Id, (String, u32, u32)>,
    /// The texts of packed sources, for the rest of the host's call: an error reads one for each line of its `stack`.
    pub(crate) texts: std::cell::RefCell<Vec<std::sync::Arc<String>>>,
    pub(crate) suspension: crate::suspend::State,
    pub classes: crate::host_object::Registry,
    pub(crate) live_id: u64,
    /// Minimum generation assigned to newly pushed root slots after tail truncation (ABA guard).
    min_gen: u32,
    /// Set once any root slot generation wraps `u32::MAX -> 1`; disables tail truncation so slots
    /// keep their full per-slot `2^32 - 1` wrap distance.
    gen_wrapped: bool,
    /// Set whenever a live root is removed; cleared at `gc_start` so `trim_idle()` knows when
    /// newly unrooted graphs need a Mark+Sweep pass even with zero new allocations.
    pub(crate) roots_removed: bool,
    pinned: Vec<RootSlot>,
    free: Vec<u32>,
    pub(crate) kept: KeptSlots,
    /// Free indices in `vm.host.functions` reclaimed from GC-swept `local_fn` objects.
    pub(crate) fn_free: Vec<usize>,
}

impl LiveRoots {
    pub(crate) fn new() -> Self {
        let live_id = next_live_id();
        register_live_store(live_id);
        Self {
            auto_drain_jobs: true,
            stack_budget: crate::run::RUN_STACK_BUDGET,
            tracked_entry: None,
            hidden: None,
            date_owners: None,
            callback_proto: None,
            error_sites: FxHashMap::default(),
            error_places: FxHashMap::default(),
            texts: Default::default(),
            suspension: Default::default(),
            classes: Default::default(),
            live_id,
            min_gen: 1,
            gen_wrapped: false,
            roots_removed: false,
            pinned: Vec::new(),
            free: Vec::new(),
            kept: KeptSlots::default(),
            fn_free: Vec::new(),
        }
    }

    pub(crate) fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        self.pinned
            .iter()
            .filter_map(|s| (!s.val.is_tombstone()).then_some(s.val))
            .chain(self.kept.roots())
    }

    fn insert(&mut self, v: Value) -> Option<Root> {
        let packed = Slot::pack(v);
        if let Some(slot) = self.free.pop() {
            let entry = &mut self.pinned[slot as usize];
            entry.val = packed;
            return Some(Root {
                live_id: self.live_id,
                slot,
                generation: entry.generation,
            });
        }
        let slot = u32::try_from(self.pinned.len()).ok()?;
        let generation = self.min_gen;
        self.pinned.push(RootSlot {
            generation,
            val: packed,
        });
        Some(Root {
            live_id: self.live_id,
            slot,
            generation,
        })
    }

    pub(crate) fn get(&self, root: Root) -> Option<Value> {
        if root.live_id != self.live_id || root.generation == 0 {
            return None;
        }
        let entry = self.pinned.get(root.slot as usize)?;
        if entry.generation != root.generation || entry.val.is_tombstone() {
            return None;
        }
        Some(entry.val.get())
    }

    fn release(&mut self, queue: &Releases) {
        for root in queue.roots.borrow_mut().drain(..) {
            self.remove(root);
        }
        for place in queue.kept.borrow_mut().drain(..) {
            self.kept.remove(place);
            self.roots_removed = true;
        }
    }

    fn remove(&mut self, root: Root) {
        if root.live_id != self.live_id || root.generation == 0 {
            return;
        }
        let Some(entry) = self.pinned.get_mut(root.slot as usize) else {
            return;
        };
        if entry.generation == root.generation && !entry.val.is_tombstone() {
            entry.val = Slot::TOMBSTONE;
            let (next, wrapped) = next_gen(entry.generation);
            entry.generation = next;
            if wrapped {
                self.gen_wrapped = true;
            }
            self.free.push(root.slot);
            self.roots_removed = true;
        }
    }

    fn needs_pinned_tail_trim(&self) -> bool {
        !self.gen_wrapped
            && matches!(self.pinned.last(), Some(s) if s.val.is_tombstone() && s.generation > 1)
    }

    fn trim_pinned_tail(&mut self) -> usize {
        if self.gen_wrapped {
            return 0;
        }
        let before = self.pinned.len();
        while let Some(slot) = self.pinned.last()
            && slot.val.is_tombstone()
            && slot.generation > 1
        {
            self.min_gen = self.min_gen.max(slot.generation);
            self.pinned.pop();
        }
        let after = self.pinned.len();
        if after < before {
            self.free.retain(|&idx| (idx as usize) < after);
        }
        before - after
    }

    pub(crate) fn needs_shrink(&self, floor: usize, trim_tail: bool) -> bool {
        (trim_tail && self.needs_pinned_tail_trim())
            || crate::collector::should_shrink_vec(&self.pinned, floor)
            || crate::collector::should_shrink_vec(&self.free, floor)
            || crate::collector::should_shrink_vec(&self.fn_free, floor)
    }

    pub(crate) fn try_shrink_pinned(
        &mut self,
        floor: usize,
        trim_tail: bool,
        work: &mut usize,
        budget: usize,
        shrunk: &mut bool,
    ) -> bool {
        if trim_tail {
            *work = work.saturating_add(self.trim_pinned_tail());
        }
        crate::collector::try_shrink_vec(&mut self.pinned, floor, work, budget, shrunk)
    }

    pub(crate) fn try_shrink_free(
        &mut self,
        floor: usize,
        work: &mut usize,
        budget: usize,
        shrunk: &mut bool,
    ) -> bool {
        crate::collector::try_shrink_vec(&mut self.free, floor, work, budget, shrunk)
    }

    pub(crate) fn try_shrink_fn_free(
        &mut self,
        floor: usize,
        work: &mut usize,
        budget: usize,
        shrunk: &mut bool,
    ) -> bool {
        crate::collector::try_shrink_vec(&mut self.fn_free, floor, work, budget, shrunk)
    }

    pub(crate) fn trim_direct(&mut self, floor: usize) {
        self.trim_pinned_tail();
        if crate::collector::should_shrink_vec(&self.pinned, floor) {
            let target = crate::collector::shrink_vec_target(self.pinned.len(), floor);
            self.pinned.shrink_to(target);
        }
        if crate::collector::should_shrink_vec(&self.free, floor) {
            let target = crate::collector::shrink_vec_target(self.free.len(), floor);
            self.free.shrink_to(target);
        }
        if crate::collector::should_shrink_vec(&self.fn_free, floor) {
            let target = crate::collector::shrink_vec_target(self.fn_free.len(), floor);
            self.fn_free.shrink_to(target);
        }
    }

    #[cfg(all(test, feature = "compiler"))]
    pub(crate) fn caps(&self) -> (usize, usize, usize, usize) {
        (
            self.pinned.len(),
            self.pinned.capacity(),
            self.free.capacity(),
            self.fn_free.capacity(),
        )
    }

    pub(crate) fn table_bytes(&self) -> usize {
        std::mem::size_of::<LiveRoots>()
            .saturating_add(self.classes.table_bytes())
            .saturating_add(crate::mem_stats::hash_table_bytes::<(Id, (u32, u32))>(
                self.error_sites.capacity(),
            ))
            .saturating_add(
                crate::mem_stats::hash_table_bytes::<(Id, (String, u32, u32))>(
                    self.error_places.capacity(),
                ),
            )
            .saturating_add(crate::mem_stats::vec_bytes(&self.pinned))
            .saturating_add(crate::mem_stats::vec_bytes(&self.kept.all))
            .saturating_add(crate::mem_stats::vec_bytes(&self.kept.free))
            .saturating_add(crate::mem_stats::vec_bytes(&self.free))
            .saturating_add(crate::mem_stats::vec_bytes(&self.fn_free))
    }
}

impl Drop for LiveRoots {
    fn drop(&mut self) {
        self.classes.close(self.live_id);
        unregister_live_store(self.live_id);
    }
}

/// ABA-safe monotonic object identity map (`HostCtx::object_id`), allocated lazily in
/// `Vm::object_ids` and cleared per slot as GC sweeps freed objects.
pub(crate) struct ObjIds {
    next: u64,
    map: FxHashMap<Id, u64>,
}

impl Default for ObjIds {
    fn default() -> Self {
        Self {
            next: 1,
            map: FxHashMap::default(),
        }
    }
}

impl ObjIds {
    pub(crate) fn get_or_assign(&mut self, id: Id) -> u64 {
        *self.map.entry(id).or_insert_with(|| {
            let assigned = self.next;
            let next = assigned.wrapping_add(1);
            self.next = if next == 0 { 1 } else { next };
            assigned
        })
    }

    #[inline]
    pub(crate) fn forget(&mut self, id: Id) {
        self.map.remove(&id);
    }

    pub(crate) fn needs_shrink(&self, floor: usize, min_cap: usize) -> bool {
        let cap = self.map.capacity();
        let len = self.map.len();
        let target = len.saturating_mul(2).max(min_cap);
        cap > floor && cap > target && len.saturating_mul(4) <= cap
    }

    pub(crate) fn try_shrink(
        &mut self,
        floor: usize,
        min_cap: usize,
        work: &mut usize,
        budget: usize,
        shrunk: &mut bool,
    ) -> bool {
        if !self.needs_shrink(floor, min_cap) {
            return true;
        }
        let cap = self.map.capacity();
        let len = self.map.len();
        if *shrunk || (*work > 0 && work.saturating_add(cap) >= budget) {
            return false;
        }
        self.map.shrink_to(len.saturating_mul(2).max(min_cap));
        *work = work.saturating_add(cap.max(1));
        *shrunk = true;
        true
    }

    pub(crate) fn shrink_direct(&mut self, floor: usize, min_cap: usize) {
        if self.needs_shrink(floor, min_cap) {
            let target = self.map.len().saturating_mul(2).max(min_cap);
            self.map.shrink_to(target);
        }
    }

    #[cfg(test)]
    pub(crate) fn capacity(&self) -> usize {
        self.map.capacity()
    }

    pub(crate) fn table_bytes(&self) -> usize {
        std::mem::size_of::<ObjIds>().saturating_add(
            crate::mem_stats::hash_table_bytes::<(Id, u64)>(self.map.capacity()),
        )
    }
}

// ---------- LiveSession ----------

/// A single-thread, non-snapshotable live VM session ([`Runtime::live_session`]) designed for
/// high-frequency Rust-to-JS calls with zero JS trampoline overhead.
///
/// Unlike [`Session`](crate::Session), `LiveSession` is `!Send + !Sync`, supports direct
/// [`LiveSession::enter`] closures without `'static` bounds, pins values with O(1) [`Root`] handles,
/// registers GC-reclaimed single-thread closures ([`HostCtx::local_fn`]), and stores typed
/// thread-local host state ([`LiveSession::set_data`]).
pub struct LiveSession {
    program: Program,
    /// Marks `LiveSession` as `!Send + !Sync`.
    _not_send: PhantomData<Rc<()>>,
}

impl LiveSession {
    /// Starts a live session using only `rt`'s precompiled boot modules (no top-level JavaScript
    /// source compilation), ready for [`LiveSession::enter`] and [`LiveSession::eval_compiled`].
    ///
    /// Works identically whether `psychoscript` is built with or without the `compiler` feature.
    pub fn start_boot_only(rt: &Runtime, options: &ProgramOptions) -> Result<Self, Diagnostic> {
        let empty = crate::Compiled::empty();
        Self::start(rt, Code::Compiled(&empty), options)
    }

    pub(crate) fn start(
        rt: &Runtime,
        code: Code<'_>,
        options: &ProgramOptions,
    ) -> Result<Self, Diagnostic> {
        let mut program = Program::live_session(rt, code, options);
        let outcome = program.drive_session_start_guarded();
        match outcome.result {
            Ok(_) => {
                // LiveSession does not expose durable Session::call exports; drop SessionState
                // after startup so top-level return values are never pinned and later eval_compiled
                // / eval_module calls cross their return values normally.
                if let Some(vm) = program.session_vm() {
                    vm.session = None;
                }
                Ok(Self {
                    program,
                    _not_send: PhantomData,
                })
            }
            Err(diag) => Err(diag),
        }
    }

    pub(crate) fn vm(&self) -> &Vm {
        self.program
            .session_vm_ref()
            .expect("live session always owns a running VM")
    }

    pub(crate) fn vm_mut(&mut self) -> &mut Vm {
        self.program
            .session_vm()
            .expect("live session always owns a running VM")
    }

    fn live_id(&self) -> u64 {
        self.vm()
            .live
            .as_deref()
            .expect("live session always has LiveRoots")
            .live_id
    }

    #[inline]
    fn run_live_entry<R>(
        vm: &mut Vm,
        f: impl FnOnce(&mut HostCtx<'_>) -> R,
    ) -> Result<R, Diagnostic> {
        let budget = vm
            .live
            .as_ref()
            .map_or(crate::run::RUN_STACK_BUDGET, |l| l.stack_budget);
        crate::native_stack::enter(budget, |room| {
            vm.move_to(room);
            Self::run_entry_here(vm, f)
        })
    }

    #[inline]
    fn run_entry_here<R>(
        vm: &mut Vm,
        f: impl FnOnce(&mut HostCtx<'_>) -> R,
    ) -> Result<R, Diagnostic> {
        let span = if vm.limits.timeout_ms.is_some() || vm.limits.slice_ms.is_some() {
            let now = Instant::now();
            vm.start = now;
            vm.start_cpu_meter();
            // When only `slice_ms` is set (no `timeout_ms`), defer `ThreadClock::current_now()`
            // until `slice_over` passes `SLICE_SLACK` so short UI entries avoid thread-CPU
            // syscalls and per-host-call `Instant::now()` reads.
            if vm.limits.timeout_ms.is_some()
                && let Some(c) = &mut vm.cpu
            {
                c.enter_at(now);
            }
            if vm.limits.slice_ms.is_some() {
                vm.slice_restart_at(now);
            }
            vm.host_span_at(now)
        } else {
            None
        };

        vm.drain_releases();
        // Each entry gets the whole step budget, as it gets the whole timeout. Settle any
        // leftover budget from the prior entry before zeroing `steps` so `start_handover_fuel`
        // runs `rebudget()` once against a clean zeroed counter.
        if vm.limits.max_steps.is_some() {
            vm.settle_budget();
            vm.host.meter.steps = 0;
        }
        vm.start_handover_fuel();

        vm.gc_note_entry();
        let used_before = vm.gc_used();
        // A panic in the host closure, in queued microtasks drained before exit, or in the
        // interpreter under them, fails the session instead of unwinding into the host: the VM may
        // be torn, so it is not used again.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut ctx = HostCtx::new(&mut *vm, span);
            ctx.outermost = true;
            let r = f(&mut ctx);
            let (vm, span) = ctx.into_parts();
            vm.end_host_span(span);
            if vm.fatal.is_none()
                && vm.live.as_ref().is_some_and(|l| l.auto_drain_jobs)
                && vm.has_pending_work()
            {
                vm.drain_jobs();
            }
            r
        }));
        let result = match caught {
            Ok(r) => r,
            Err(_) => {
                const MESSAGE: &str = "The host panicked during a live session call.";
                vm.fatal.get_or_insert_with(|| {
                    (crate::DiagnosticKind::ExecutionFailure, MESSAGE.into())
                });
                return Err(crate::run::diagnostic(
                    crate::DiagnosticKind::ExecutionFailure,
                    MESSAGE.into(),
                ));
            }
        };
        if vm.fatal.is_none() {
            vm.gc_live_exit(used_before);
            vm.heap_enter_end();
            if !vm.heap.marking && vm.shapes.should_reclaim_on_exit(vm.gc_cycles()) {
                vm.reclaim_dead_shapes();
            }
        }
        #[cfg(feature = "gc-stats")]
        vm.publish_stats();

        if let Some((kind, message)) = &vm.fatal {
            return Err(crate::run::fatal_diagnostic(
                vm,
                vm.source.text.kept(),
                kind.clone(),
                message.clone(),
            ));
        }
        Ok(result)
    }

    /// Defaults to true. Set false before the first handler when the host
    /// interleaves promise reactions with its event loop.
    pub fn set_auto_drain_jobs(&mut self, enabled: bool) {
        self.vm_mut().live.as_mut().unwrap().auto_drain_jobs = enabled;
    }

    /// The native stack an entry may use before calls fail with a RangeError. The caller's thread must have more.
    pub fn set_stack_budget(&mut self, bytes: usize) {
        self.vm_mut().live.as_mut().unwrap().stack_budget = bytes;
    }

    /// Whether there are queued JS jobs or ready host tasks to poll.
    pub fn has_jobs(&self) -> bool {
        self.vm().fatal.is_none() && self.vm().has_pending_work()
    }

    /// Run at most one JS job, even when automatic draining is enabled.
    /// Returns false on an empty queue or fatal error. Use try_run_job to
    /// distinguish a fatal error from an idle session.
    pub fn run_job(&mut self) -> bool {
        self.try_run_job().unwrap_or(false)
    }

    pub fn try_run_job(&mut self) -> Result<bool, Diagnostic> {
        let auto = self.vm().live.as_ref().unwrap().auto_drain_jobs;
        self.set_auto_drain_jobs(false);
        let result = self.enter(|ctx| ctx.vm_mut().run_next_job());
        self.set_auto_drain_jobs(auto);
        result
    }

    /// Runs `f` directly inside the live VM with no `'static` bound and no JS wrapper overhead.
    ///
    /// Resets per-entry limits (`timeout_ms`, `Clock::ThreadCpu`, `slice_ms`, native stack base),
    /// runs `f(&mut ctx)`, drains ready jobs if automatic draining is enabled, runs exit GC and
    /// heap-limit accounting when not fatal, and returns `Ok(r)` or `Err(diag)` if a fatal
    /// limit/error occurred (which also sticks for all subsequent entries).
    ///
    /// Garbage collection does not run while `f(&mut ctx)` executes, but in a call it allowed with
    /// [`HostCtx::collect_in_next_call`] (so unrooted [`Val`] locals
    /// on the Rust stack stay valid, bounded by `Limits::max_objects` per single entry). On normal
    /// low-allocation entries with no queued microtasks, exit GC executes at most one bounded
    /// incremental step immediately after `f` returns; queued microtasks may also trigger
    /// incremental steps during draining, and high-allocation bursts that cross the GC trigger (or
    /// approach `Limits::max_objects` / `Limits::max_strings`) pay down proportional debt to keep heap growth
    /// bounded. Call [`LiveSession::collect_garbage`] when entering a rest period where a full
    /// collection cycle is desired. In long-lived render loops, call [`LiveSession::take_logs`]
    /// and [`LiveSession::take_unhandled_rejections`] periodically so buffered logs and rejected
    /// promises do not accumulate.
    pub fn enter<R>(&mut self, f: impl FnOnce(&mut HostCtx<'_>) -> R) -> Result<R, Diagnostic> {
        let vm = self.vm();
        if let Some((kind, message)) = &vm.fatal {
            return Err(crate::run::fatal_diagnostic(
                vm,
                vm.source.text.kept(),
                kind.clone(),
                message.clone(),
            ));
        }
        let vm = self.vm_mut();

        // Resets any per-entry `CpuMeter` state without folding discarded exit totals however the
        // entry ends, and poisons the VM on an unwind that escapes it so a caught panic cannot
        // leave a half-unwound VM usable.
        struct LeanEnterGuard<'v> {
            vm: &'v mut Vm,
        }
        impl Drop for LeanEnterGuard<'_> {
            fn drop(&mut self) {
                self.vm.end_reading();
                if let Some(c) = &mut self.vm.cpu {
                    c.reset();
                }
                if std::thread::panicking() {
                    self.vm.fatal.get_or_insert_with(|| {
                        (
                            crate::DiagnosticKind::ExecutionFailure,
                            "The host panicked during a live session call.".into(),
                        )
                    });
                }
            }
        }
        let guard = LeanEnterGuard { vm };
        let result = Self::run_live_entry(&mut *guard.vm, f);
        drop(guard);
        result
    }

    /// [`LiveSession::enter`] under `limits` for this call only.
    ///
    /// The call's timeouts, slice and step budget count from it, its heap limit is enforced for it, and the session's
    /// own limits are back afterwards, whether the call returns or panics (a panic fails the session, as
    /// [`LiveSession::enter`] does). The limits are checked as [`Runtime::limits`](crate::Runtime::limits) checks
    /// them, but an invalid set is refused with a `Diagnostic` rather than a panic, and leaves the session as it was.
    pub fn enter_with<R>(
        &mut self,
        limits: &Limits,
        f: impl FnOnce(&mut HostCtx<'_>) -> R,
    ) -> Result<R, Diagnostic> {
        if let Err(message) = limits.validate() {
            return Err(crate::run::diagnostic(
                crate::DiagnosticKind::ExecutionFailure,
                message,
            ));
        }
        let vm = self.vm();
        if let Some((kind, message)) = &vm.fatal {
            return Err(crate::run::fatal_diagnostic(
                vm,
                vm.source.text.kept(),
                kind.clone(),
                message.clone(),
            ));
        }
        let previous = *self.vm().limits;
        let vm = self.vm_mut();
        // Settle any unsettled budget under the previous limits before saving step count and overriding limits.
        vm.settle_budget();
        let previous_steps = vm.host.meter.steps;
        let saved_heap = vm.enter_heap_limit(limits.max_heap_bytes);
        let saved_cpu = if limits.clock == crate::Clock::Wall {
            vm.cpu.take()
        } else {
            None
        };
        let previous_had_slice = vm.slice.is_some();
        let saved_slice = if limits.slice_ms.is_none() {
            vm.slice.take()
        } else {
            None
        };
        *vm.limits = Limits {
            names: crate::LimitNames {
                max_objects: limits.names.max_objects.or(previous.names.max_objects),
                max_strings: limits.names.max_strings.or(previous.names.max_strings),
                max_heap_bytes: limits
                    .names
                    .max_heap_bytes
                    .or(previous.names.max_heap_bytes),
                max_result_bytes: limits
                    .names
                    .max_result_bytes
                    .or(previous.names.max_result_bytes),
            },
            ..*limits
        };
        vm.gc.apply_caps(limits);

        // Restores the limits, heap meter, clock/slice state, and step budget the session had (and resets the
        // per-entry `CpuMeter` without folding discarded exit totals) however the entry ends, and poisons the VM on
        // an unwind that escapes it so a caught panic cannot leave a half-unwound VM usable.
        struct EnterGuard<'v> {
            vm: &'v mut Vm,
            previous: Limits,
            saved_heap: Option<crate::heap::SavedHeapMeter>,
            saved_cpu: Option<Box<crate::cpu::CpuMeter>>,
            saved_slice: Option<Box<crate::cpu::Slice>>,
            previous_had_slice: bool,
            previous_steps: u64,
        }
        impl Drop for EnterGuard<'_> {
            fn drop(&mut self) {
                self.vm.end_reading();
                *self.vm.limits = self.previous;
                self.vm.gc.apply_caps(&self.previous);
                if let Some(saved) = self.saved_heap.take() {
                    self.vm.restore_heap_limit(saved);
                }
                if self.previous.clock == crate::Clock::Wall {
                    self.vm.cpu = None;
                } else if let Some(mut c) = self.saved_cpu.take() {
                    c.reset();
                    self.vm.cpu = Some(c);
                } else if let Some(c) = &mut self.vm.cpu {
                    c.reset();
                }
                if self.previous.slice_ms.is_none() {
                    self.vm.slice = None;
                } else if let Some(s) = self.saved_slice.take() {
                    self.vm.slice = Some(s);
                } else if !self.previous_had_slice {
                    self.vm.slice = None;
                }
                self.vm.settle_budget();
                self.vm.host.meter.steps = self.previous_steps;
                self.vm.rebudget();
                if std::thread::panicking() {
                    self.vm.fatal.get_or_insert_with(|| {
                        (
                            crate::DiagnosticKind::ExecutionFailure,
                            "The host panicked during a live session call.".into(),
                        )
                    });
                }
            }
        }
        let guard = EnterGuard {
            vm,
            previous,
            saved_heap: Some(saved_heap),
            saved_cpu,
            saved_slice,
            previous_had_slice,
            previous_steps,
        };
        let result = Self::run_live_entry(&mut *guard.vm, f);
        drop(guard);
        result
    }

    /// Drains and returns all lines logged via `console.*` since the last call.
    ///
    /// Call periodically in long-lived render loops to avoid unbounded log buffering.
    pub fn take_logs(&mut self) -> Vec<String> {
        self.vm_mut()
            .take_logs()
            .0
            .into_iter()
            .map(|l| crate::strings::host_text(&l).into_owned())
            .collect()
    }

    /// Drains all unhandled promise rejections recorded so far and returns their formatted reasons
    /// without invoking JavaScript.
    ///
    /// Because queued unhandled rejections are GC roots until drained, call periodically in
    /// long-lived render loops so rejected promises and their reasons can be collected.
    pub fn take_unhandled_rejections(&mut self) -> Vec<String> {
        let vm = self.vm_mut();
        let unhandled = std::mem::take(&mut vm.host.unhandled);
        unhandled
            .into_iter()
            .map(|(_, reason)| crate::session::format_val_readonly(vm, reason))
            .collect()
    }

    /// Unpins a slice of [`Root`] handles in O(1) per root without entering JS.
    pub fn unroot(&mut self, roots: &[Root]) {
        if let Some(live) = self.vm_mut().live.as_deref_mut() {
            for &root in roots {
                live.remove(root);
            }
        }
    }

    /// Stores a typed single-thread host value associated with this `LiveSession`, replacing any
    /// previous value of type `T`.
    pub fn set_data<T: 'static>(&mut self, val: T) {
        store_set_data(self.live_id(), val);
    }

    /// Borrows the typed host value `T` stored on this `LiveSession`, if present.
    pub fn with_data<T: 'static, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        store_with_data(self.live_id(), f)
    }

    /// Mutably borrows the typed host value `T` stored on this `LiveSession`, if present.
    pub fn with_data_mut<T: 'static, R>(&mut self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        store_with_data_mut(self.live_id(), f)
    }

    /// Measures and returns the live reachable heap bytes of this session in the size model of
    /// [`Limits::max_heap_bytes`](crate::Limits::max_heap_bytes).
    pub fn heap_bytes(&self) -> usize {
        let vm = self.vm();
        let bytes = crate::heap::measure(vm);
        vm.host.run.set_heap_bytes(bytes);
        bytes as usize
    }

    /// Returns a detailed breakdown of approximate heap and VM-table bytes allocated by this
    /// session. See [`AllocatedBytes`](crate::AllocatedBytes) for what is included and excluded.
    pub fn allocated_bytes(&self) -> crate::AllocatedBytes {
        self.vm().allocated_bytes()
    }

    /// Returns a detailed breakdown of approximate heap and VM-table bytes allocated by this
    /// session, deduplicating shared `Arc` allocations (`ProtoMeta`, `FuncProto`, module sources,
    /// shared host globals/buffers) against `seen_shared` across multiple sessions.
    ///
    /// Pass a fresh `seen_shared` set for each measurement pass and keep all measured sessions
    /// alive until the pass finishes so freed heap addresses are never reused mid-pass.
    pub fn allocated_bytes_dedup(
        &self,
        seen_shared: &mut std::collections::HashSet<usize>,
    ) -> crate::AllocatedBytes {
        self.vm().allocated_bytes_dedup(seen_shared)
    }

    /// Runs one bounded incremental GC step when a cycle is running or due and the VM is not busy.
    pub fn gc_step(&mut self) {
        self.vm_mut().drain_releases();
        self.vm_mut().gc_step_bounded();
        self.forget_units();
    }

    /// Lets go of the code units kept of long texts that were read by position. For the end of whatever ran a program: one
    /// that goes on reading a text after it makes them once more, which is one walk over it.
    pub fn forget_units(&mut self) {
        self.vm_mut().atoms.forget_units();
    }

    /// For a host with nothing else to do: runs one step of a GC cycle that is running or worth it, if `go`, and says
    /// whether there is more. From the first call on, the session leaves its collecting to these calls until much more
    /// is in use than after the last cycle.
    pub fn gc_while_idle(&mut self, go: bool) -> bool {
        let vm = self.vm_mut();
        if go {
            vm.drain_releases();
        }
        let more = vm.gc_while_idle(go);
        // The host may have run a program after the turn's step.
        self.forget_units();
        more
    }

    /// Makes one more cycle worth it for [`gc_while_idle`](Self::gc_while_idle), however little was made since the last.
    pub fn want_gc(&mut self) {
        self.vm_mut().gc.wanted = true;
    }

    /// Gives back most of what long tables have left to grow. For a host that is going to be still.
    pub fn tighten(&mut self) {
        self.forget_units();
        self.vm_mut().tighten();
    }

    /// Puts the first cycle off until as much is in use as makes a program that computes collect, or until
    /// [`want_gc`](Self::want_gc) or [`collect_garbage`](Self::collect_garbage). For a host whose start makes objects that stay.
    pub fn defer_first_gc(&mut self) {
        self.vm_mut().gc.starting = true;
    }

    /// Finishes any in-progress GC cycle and runs one complete
    /// `Idle -> Mark -> SweepWeak -> Sweep -> Trim -> Idle` collection cycle, reclaiming dead JS
    /// objects and their associated [`HostCtx::local_fn`] closures.
    pub fn collect_garbage(&mut self) {
        let vm = self.vm_mut();
        vm.drain_releases();
        vm.gc_collect_full();
        vm.reclaim_dead_shapes();
        self.forget_units();
    }

    /// Reclaims idle memory down to full-collection floors (heap chunks, auxiliary arenas, VM
    /// execution tables, pinned-root tables, local-function stores, and object-ID maps) without
    /// forcing a redundant double-pass GC cycle when live objects are already settled.
    ///
    /// Runs a Mark+Sweep pass when uncollected allocations, mid-cycle floating garbage (host or JS
    /// entries while a cycle was active), an active short-string arena, or newly unrooted [`Root`]
    /// handles exist; pure-JS reference drops while idle with zero new allocations and zero unroots
    /// require [`LiveSession::collect_garbage`]. No-op if the VM is currently busy inside a
    /// conversion replay or native JSON walk.
    pub fn trim_idle(&mut self) {
        let vm = self.vm_mut();
        vm.drain_releases();
        vm.gc_trim_idle();
        vm.reclaim_dead_shapes();
        self.forget_units();
    }

    /// Merges a precompiled [`CompiledModule`] into this session and executes it synchronously.
    pub fn eval_compiled(&mut self, module: &CompiledModule) -> Outcome {
        let outcome = self.program.drive_session_guarded(|vm| {
            vm.gc_note_entry();
            crate::session::eval_compiled_in_session(vm, module);
        });
        if let Some(vm) = self.program.session_vm() {
            vm.gc_note_entry();
        }
        outcome
    }

    /// Compiles `source` as a synchronous named module (respecting
    /// [`Limits::max_source_bytes`](crate::Limits::max_source_bytes)) and executes it in this
    /// session.
    pub fn eval_module(&mut self, source: &str, name: &str) -> Outcome {
        let vm = self.vm_mut();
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

    /// Whether this session has terminated with a fatal error (such as timeout or memory limit).
    pub fn is_fatal(&self) -> bool {
        self.vm().fatal.is_some()
    }
}

// ---------- HostCtx live-session methods ----------

impl<'a> HostCtx<'a> {
    /// Pins `v` in this [`LiveSession`]'s root table so it survives garbage collection across
    /// [`LiveSession::enter`] calls. Returns `None` outside a [`LiveSession`] or if `v` is doomed.
    pub fn root(&mut self, v: Val<'a>) -> Option<Root> {
        let vm = self.vm_mut();
        vm.live.as_deref()?;
        if vm.gc_is_doomed(v.v()) {
            return None;
        }
        // SATB write barrier: keep newly rooted values alive if an incremental mark is active.
        if vm.heap.marking {
            vm.gc_shade_value(v.v());
        }
        vm.live.as_deref_mut()?.insert(v.v())
    }

    /// Resolves a pinned [`Root`] back to a [`Val`] in O(1). Returns `None` if the root was
    /// unrooted, belongs to a different [`LiveSession`], or points to a doomed slot.
    #[inline]
    pub fn get_root(&self, root: Root) -> Option<Val<'a>> {
        let vm = self.vm();
        let v = vm.live.as_deref()?.get(root)?;
        if vm.gc_is_doomed(v) {
            return None;
        }
        Some(Val::of(v))
    }

    /// Unpins `root` in O(1). Safe no-op for stale roots, foreign roots, or outside a
    /// [`LiveSession`].
    pub fn unroot(&mut self, root: Root) {
        if let Some(live) = self.vm_mut().live.as_deref_mut() {
            live.remove(root);
        }
    }

    /// Creates a JS function backed by a single-thread Rust closure (no `Send + Sync` required).
    /// The closure is automatically reclaimed from thread-local storage when GC sweeps the JS
    /// function object.
    ///
    /// Returns `Err(TypeError)` if called outside a [`LiveSession`].
    pub fn local_fn<F>(&mut self, name: &str, f: F) -> Result<Val<'a>, Val<'a>>
    where
        F: for<'b> Fn(&mut HostCtx<'b>, Args<'b>) -> Result<Val<'b>, Val<'b>> + 'static,
    {
        let Some(live_id) = self.vm().live.as_deref().map(|l| l.live_id) else {
            return Err(
                self.type_error("HostCtx::local_fn can only be called inside a LiveSession.")
            );
        };
        let func: Rc<LocalFn> = Rc::new(f);
        let Some((slot, generation)) = insert_local_fn(live_id, func) else {
            return Err(self.type_error("Failed to register local host function."));
        };
        let vm = self.vm_mut();
        let entry = FnEntry {
            f: Callee::Local {
                live_id,
                slot,
                generation,
                method: None,
            },
            label: name.to_owned(),
            path: None,
            owner: None,
            installed: false,
            reclaimable: true,
        };
        let index = match vm.live.as_deref_mut().and_then(|l| l.fn_free.pop()) {
            Some(idx) => {
                vm.host.functions[idx] = entry;
                idx
            }
            None => {
                let idx = vm.host.functions.len();
                vm.host.functions.push(entry);
                idx
            }
        };
        let fn_name = crate::strings::external_text(name.to_owned());
        let made = crate::host::native(
            vm,
            &fn_name,
            0,
            crate::host::host_native,
            Value::Num(index as f64),
        );
        Ok(Val::of(made))
    }

    /// Stores a typed single-thread host value on the enclosing [`LiveSession`]. No-op outside a
    /// [`LiveSession`].
    pub fn set_data<T: 'static>(&mut self, val: T) {
        if let Some(live_id) = self.vm().live.as_deref().map(|l| l.live_id) {
            store_set_data(live_id, val);
        }
    }

    /// Borrows the typed host value `T` on the enclosing [`LiveSession`], if present.
    pub fn with_data<T: 'static, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let live_id = self.vm().live.as_deref()?.live_id;
        store_with_data(live_id, f)
    }

    /// Mutably borrows the typed host value `T` on the enclosing [`LiveSession`], if present.
    pub fn with_data_mut<T: 'static, R>(&mut self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let live_id = self.vm().live.as_deref()?.live_id;
        store_with_data_mut(live_id, f)
    }
}

// `Vm`, `Session`, and `Program` remain `Send` even with `LiveSession` support.
const _: () = {
    const fn is_send<T: Send>() {}
    is_send::<Vm>();
    is_send::<crate::Session>();
    is_send::<Program>();
};

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "compiler")]
    use crate::object::{FROZEN, Kind, Obj};

    #[cfg(feature = "compiler")]
    #[test]
    fn a_packed_text_is_there_while_an_error_reads_it() {
        use crate::{CompiledFunctions, FunctionBody, FunctionSpec, Resolution};
        let body = "const deep = n => n ? deep(n - 1) : null.x;\ntry { deep(4) } catch (e) { return e.stack }";
        let src = format!("// {}\n{body}", "é words ".repeat(100));
        let at = src.len() - body.len();
        let spec = FunctionSpec {
            body: FunctionBody::Statements,
            ..FunctionSpec::expression("stack", at..src.len())
        };
        let plain =
            crate::compile_functions("f.qml", &src, &[spec], |_, _| Resolution::Global).unwrap();
        let bytes = CompiledFunctions::pack(&plain.to_bytes()).unwrap().unwrap();
        let packed = CompiledFunctions::from_shared_bytes(&bytes.into()).unwrap();
        let stack = |code: &CompiledFunctions, texts: usize| {
            let mut s = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
            let set = s.enter(|ctx| ctx.load_functions(code, 1).unwrap()).unwrap();
            let read = |s: &mut LiveSession| {
                let stack = s.enter(|ctx| {
                    let v = ctx.call_function(&set, 0, 0, Val::undefined(), &[]).unwrap();
                    let live = ctx.vm_mut().live.as_ref().unwrap();
                    // One for all lines.
                    assert_eq!(live.texts.borrow().len(), texts);
                    ctx.text(v).unwrap().to_string()
                });
                let live = s.vm_mut().live.as_mut().unwrap();
                assert_eq!(live.texts.get_mut().capacity(), 0);
                stack.unwrap()
            };
            let first = read(&mut s);
            assert!(!code.source().is_inflated());
            assert_eq!(read(&mut s), first);
            first
        };
        let expected = stack(&plain, 0);
        assert!(expected.lines().count() == 6 && expected.contains("f.qml:2"), "{expected}");
        assert_eq!(stack(&packed, 1), expected);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn doomed_values_rejected_in_sweep_weak_and_sweep() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session(
                "const wm = new WeakMap(); wm.set({}, 1); return undefined;",
                &ProgramOptions::new(),
            )
            .unwrap();

        // Pin a live object and also create an unreferenced (doomed) object directly on the heap.
        let (live_id, doomed_id, live_root) = {
            let vm = session.vm_mut();
            let live_obj = vm.alloc(Obj::new(None, Kind::Ordinary));
            vm.heap[live_obj as usize].flags |= FROZEN;
            let doomed_obj = vm.alloc(Obj::new(None, Kind::Ordinary));
            vm.heap[doomed_obj as usize].flags |= FROZEN;
            let live_root = vm
                .live
                .as_deref_mut()
                .unwrap()
                .insert(Value::Obj(live_obj))
                .unwrap();
            (live_obj, doomed_obj, live_root)
        };

        // Run GC up to SweepWeak (or Sweep if WeakMap wasn't reached): allocate a WeakMap root so
        // marking reaches a weak table and enters SweepWeak (`Phase::Mark && !heap.marking`).
        let wm_root = session
            .enter(|ctx| {
                let wm = ctx
                    .eval_module(
                        "const m = new WeakMap(); for (let i = 0; i < 64; i++) m.set({}, i); return m;",
                        "wm.js",
                    )
                    .unwrap();
                ctx.root(wm).unwrap()
            })
            .unwrap();

        // Advance incremental GC step by step to observe SweepWeak and Sweep phases.
        let vm = session.vm_mut();
        // Force a fresh cycle, then allocate enough transient objects after `live_id` so the
        // next `Sweep` spans multiple steps (pausing with `live_id < obj_sweep.0 < doomed_2`).
        vm.gc_collect_full();
        for _ in 0..4000 {
            vm.alloc(Obj::new(None, Kind::Ordinary));
        }
        let doomed_2 = vm.alloc(Obj::new(None, Kind::Ordinary));
        vm.heap[doomed_2 as usize].flags |= FROZEN;

        // Start a cycle manually via gc_step_bounded by requesting collection, then step until
        // `doomed_2` becomes doomed (in SweepWeak or ahead of obj_sweep cursor in Sweep).
        let mut saw_doomed = false;
        let mut saw_live_behind_sweep = false;
        // Trigger a cycle via allocation or directly starting GC.
        vm.gc_start_for_test();
        for _ in 0..10_000 {
            if vm.gc_is_doomed(Value::Obj(doomed_2)) {
                saw_doomed = true;
                // Verify HostCtx rejects doomed_2 for root, get_root, is_frozen, object_id, and set_global.
                let mut ctx = HostCtx::new(vm, None);
                let doomed_val = Val::of(Value::Obj(doomed_2));
                assert!(ctx.root(doomed_val).is_none());
                assert!(!ctx.is_frozen(doomed_val));
                assert!(ctx.object_id(doomed_val).is_none());
                // Live root must STILL resolve cleanly!
                let kept = ctx.get_root(live_root).expect("live root must stay valid");
                assert!(ctx.is_frozen(kept));
                assert!(ctx.object_id(kept).is_some());
                // Also verify a synthetic root pointing to doomed_2 is rejected by get_root!
                let synthetic = ctx
                    .vm_mut()
                    .live
                    .as_deref_mut()
                    .unwrap()
                    .insert(Value::Obj(doomed_2))
                    .unwrap();
                assert!(ctx.get_root(synthetic).is_none());
                ctx.unroot(synthetic);
            }
            if !vm.gc_is_doomed(Value::Obj(live_id)) && vm.gc_in_sweep_past(live_id) {
                saw_live_behind_sweep = true;
                let ctx = HostCtx::new(vm, None);
                assert!(ctx.get_root(live_root).is_some());
            }
            if vm.gc_step_one_for_test() {
                break;
            }
        }
        assert!(
            saw_doomed,
            "expected to observe doomed object during SweepWeak/Sweep"
        );
        assert!(
            saw_live_behind_sweep,
            "expected to observe live object behind sweep cursor"
        );
        let _ = doomed_id;
        session.unroot(&[live_root, wm_root]);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn enter_without_microtasks_runs_single_gc_step() {
        if std::env::var_os("PSYCHOSCRIPT_GC_STRESS").is_some_and(|v| v == "1") {
            return;
        }
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .unwrap();

        // Retain 40,000 objects so `trigger` (~80k) sits well above the mid-cycle debt check
        // and marking does not finish in a single step.
        let keep_root = session
            .enter(|ctx| {
                let mut items = Vec::with_capacity(40_000);
                for _ in 0..40_000 {
                    items.push(ctx.object());
                }
                let arr = ctx.array(&items);
                ctx.root(arr).unwrap()
            })
            .unwrap();
        session.collect_garbage();

        // Start a fresh cycle (`Phase::Mark`, debt = 0), then allocate 768 objects with no
        // queued microtasks. One step spends MAX_WORK/MUL (512), leaving 256 >= STEP so
        // `gc_pending()` stays true; a duplicate step inside empty `drain_jobs()` would drain
        // the remaining 256 debt and leave `gc_pending() == false`.
        session.vm_mut().gc_start_for_test();
        session
            .enter(|ctx| {
                for _ in 0..768 {
                    let _ = ctx.object();
                }
            })
            .unwrap();
        assert!(
            session.vm().gc_pending(),
            "empty drain_jobs() must not consume a second GC step during enter()"
        );
        session.unroot(&[keep_root]);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn spare_frames_are_capped_and_clear_extra_on_return() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        session
            .enter(|ctx| {
                let res = ctx
                    .eval_module(
                        r#"
                        let captured = 1;
                        function deep(n, ...rest) {
                            if (n <= 0) return captured + rest.length;
                            captured += 1;
                            return deep(n - 1, 1, 2, 3) + 1;
                        }
                        return deep(350, 10, 20, 30);
                        "#,
                        "deep_spare.js",
                    )
                    .expect("deep eval");
                assert_eq!(res.as_f64(), Some(704.0));
            })
            .expect("enter");

        let vm = session.vm();
        assert!(
            vm.spare_frames.len() <= crate::vm::MAX_SPARE_FRAMES,
            "expected spare_frames <= {}, got {}",
            crate::vm::MAX_SPARE_FRAMES,
            vm.spare_frames.len()
        );
        assert!(
            !vm.spare_frames.is_empty(),
            "expected spare_frames to retain retired frames up to cap"
        );
        for frame in &vm.spare_frames {
            assert!(
                frame.extra.is_empty(),
                "retired spare frame must release extra args on return"
            );
        }

        // `trim_idle()` drops all cached spare frames (releasing any retained `upvals`).
        session.trim_idle();
        assert_eq!(session.vm().spare_frames.len(), 0);
        assert_eq!(session.vm().spare_frames.capacity(), 0);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn trim_idle_reclaims_chunks_vm_tables_live_tables_and_preserves_aba_safety() {
        let stress = std::env::var_os("PSYCHOSCRIPT_GC_STRESS").is_some_and(|v| v == "1");
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        // 1. After `gc_live_exit` completes in `LiveExit` mode (keeping 2–3 chunks headroom while
        //    reclaiming multi-chunk bursts), `trim_idle()` shrinks trailing chunks to 1 without
        //    double-pass GC.
        if !stress {
            let keep = session
                .enter(|ctx| {
                    let k = ctx.object();
                    for _ in 0..2_000 {
                        let _ = ctx.object();
                    }
                    ctx.root(k).expect("keep root")
                })
                .expect("enter live-exit burst");
            for _ in 0..64 {
                if session.vm().gc_is_idle() {
                    break;
                }
                session.enter(|_| {}).expect("quiet enter");
            }
            assert!(session.vm().gc_is_idle());
            assert!(
                (2..=3).contains(&session.vm().heap.chunk_count()),
                "LiveExit gc_live_exit should keep 2–3 chunk headroom before trim_idle, got {}",
                session.vm().heap.chunk_count()
            );
            session.trim_idle();
            assert_eq!(
                session.vm().heap.chunk_count(),
                1,
                "trim_idle() must reclaim LiveExit chunks down to 1 chunk"
            );
            session.unroot(&[keep]);
        }

        // 2. Grow VM execution tables (stack, frames, spare_frames, jobs, coroutines, arg_pool,
        //    concat_parts) and verify `trim_idle()` shrinks every one cleanly.
        session
            .enter(|ctx| {
                ctx.eval_module(
                    r#"
                    function rec(n) { return n <= 0 ? 0 : rec(n - 1) + 1; }
                    rec(250);
                    const nums = [];
                    for (let i = 0; i < 200; i++) nums.push(i);
                    Math.max(...nums);
                    let s = "";
                    for (let i = 0; i < 80; i++) s = `${s}${i}_`;
                    async function step(i) { return (await Promise.resolve(i)) + 1; }
                    const ps = [];
                    for (let i = 0; i < 200; i++) ps.push(step(i));
                    return Promise.all(ps);
                    "#,
                    "vm_tables_spike.js",
                )
                .expect("vm_tables_spike");
            })
            .expect("enter vm tables spike");

        if !stress {
            assert!(session.vm().coroutines.len() >= 200);
        }
        session.trim_idle();
        {
            let vm = session.vm();
            assert_eq!(vm.spare_frames.capacity(), 0);
            assert_eq!(vm.jobs.capacity(), 0);
            assert!(vm.coroutines.len() <= 1);
            assert!(vm.coroutines.capacity() <= 2);
            assert_eq!(vm.free_coroutines.capacity(), 0);
            assert_eq!(vm.arg_pool.capacity(), 0);
            assert_eq!(vm.concat_parts.capacity(), 0);
            assert!(vm.stack.capacity() <= 128);
            assert!(vm.frames.capacity() <= 64);
        }

        // 3. Grow `LiveRoots`, `LiveStore`, `ObjIds`, and `vm.host.functions` via pure-Rust
        //    `HostCtx` calls, verify `trim_idle()` reclaims all four, and verify ABA safety.
        let (first_stale, last_stale) = session
            .enter(|ctx| {
                let mut roots = Vec::with_capacity(500);
                for i in 0..500u32 {
                    let o = ctx.object();
                    assert!(ctx.object_id(o).is_some());
                    roots.push(ctx.root(o).expect("root"));
                    let _ = ctx
                        .local_fn("tmp", move |_, _| Ok(Val::num(i as f64)))
                        .expect("local_fn");
                }
                let first = roots[0];
                let last = *roots.last().expect("last root");
                for r in roots {
                    ctx.unroot(r);
                }
                (first, last)
            })
            .expect("enter live tables spike");

        if !stress {
            assert!(
                session.vm().host.functions.len() >= session.vm().snapshot_base.functions + 500
            );
            assert!(session.vm().live.as_deref().unwrap().caps().0 >= 500);
            assert!(live_store_caps(session.live_id()).0 >= 500);
        }

        session.trim_idle();
        assert_eq!(session.vm().heap.chunk_count(), 1);
        assert_eq!(
            session.vm().host.functions.len(),
            session.vm().snapshot_base.functions
        );
        assert_eq!(session.vm().live.as_deref().unwrap().caps(), (0, 0, 0, 0));
        assert_eq!(live_store_caps(session.live_id()), (0, 0, 0));
        let oids = session.vm().object_ids.borrow();
        assert_eq!(oids.as_deref().unwrap().capacity(), 0);
        drop(oids);

        // Stale roots from truncated slots must stay invalid even after slot 0 is reused, and
        // fresh `local_fn` slots must work cleanly.
        let fresh_root = session
            .enter(|ctx| {
                assert!(ctx.get_root(first_stale).is_none());
                assert!(ctx.get_root(last_stale).is_none());
                let fresh_obj = ctx.object();
                let fresh_root = ctx.root(fresh_obj).expect("fresh root");
                assert!(ctx.get_root(first_stale).is_none());
                assert!(ctx.get_root(fresh_root).is_some());

                let f = ctx
                    .local_fn("fresh", |_, _| Ok(Val::num(7.0)))
                    .expect("fresh local_fn");
                let out = ctx.call(f, Val::undefined(), &[]).expect("call fresh");
                assert_eq!(out.as_f64(), Some(7.0));
                fresh_root
            })
            .expect("enter aba check");

        session.unroot(&[fresh_root]);
        session.trim_idle();
        assert_eq!(session.vm().live.as_deref().unwrap().caps(), (0, 0, 0, 0));
        assert_eq!(live_store_caps(session.live_id()), (0, 0, 0));
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn trim_idle_collects_graph_unrooted_after_settled_gc() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        // Pin a 64 KiB Uint8Array + multi-chunk object graph, settle GC completely, then unroot
        // with zero new allocations and verify `trim_idle()` collects the newly unreachable graph.
        let root = session
            .enter(|ctx| {
                let payload = ctx
                    .eval_module(
                        r#"
                        const items = [];
                        for (let i = 0; i < 3000; i++) items.push({ i });
                        return { buf: new Uint8Array(65536), items };
                        "#,
                        "unroot_graph.js",
                    )
                    .expect("eval graph");
                ctx.root(payload).expect("root")
            })
            .expect("enter");

        session.collect_garbage();
        let before = session.allocated_bytes();
        assert!(before.heap_payload >= 65536);
        assert!(session.vm().heap.chunk_count() >= 2);

        // Zero new allocations — only unroot and call `trim_idle()`.
        session.unroot(&[root]);
        session.trim_idle();

        let after = session.allocated_bytes();
        assert!(
            after.heap_payload + 65536 <= before.heap_payload,
            "trim_idle() must collect unrooted Uint8Array: before={before:?}, after={after:?}"
        );
        assert_eq!(session.vm().heap.chunk_count(), 1);
        assert_eq!(session.vm().live.as_deref().unwrap().caps(), (0, 0, 0, 0));
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn trim_idle_invoked_mid_gc_cycle_reaches_full_floors_and_collects_mid_cycle_unroot() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        let pinned_buf = session
            .enter(|ctx| {
                let buf = ctx
                    .eval_module("return new Uint8Array(65536);", "mid_buf.js")
                    .expect("buf");
                let r = ctx.root(buf).expect("root buf");
                for _ in 0..2_000 {
                    let _ = ctx.object();
                }
                for i in 0..4_000u32 {
                    let _ = ctx.string(&format!("mid_str_{i}"));
                }
                r
            })
            .expect("enter mid spike");

        // Start a `Compute` cycle so `pinned_buf` is marked in the cycle's snapshot, step partway
        // into the cycle, unroot `pinned_buf` mid-cycle, then call `trim_idle()` once.
        session.vm_mut().gc_start_for_test();
        let _ = session.vm_mut().gc_step_one_for_test();
        assert!(!session.vm().gc_is_idle());

        let before = session.allocated_bytes();
        session.unroot(&[pinned_buf]);
        session.trim_idle();

        let after = session.allocated_bytes();
        assert!(session.vm().gc_is_idle());
        assert_eq!(session.vm().heap.chunk_count(), 1);
        assert_eq!(session.vm().spare_frames.capacity(), 0);
        assert_eq!(session.vm().live.as_deref().unwrap().caps(), (0, 0, 0, 0));
        assert!(
            after.heap_payload + 65536 <= before.heap_payload,
            "mid-cycle unroot must be collected by trim_idle(): before={before:?}, after={after:?}"
        );
        assert!(
            session.vm().atoms.bufs.capacity() <= 2048,
            "mid-cycle trim_idle() must lower string arena to Full floor, got {}",
            session.vm().atoms.bufs.capacity()
        );
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn trim_idle_invoked_mid_gc_cycle_collects_floating_garbage() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        // Seed enough objects so a single incremental step does not finish the cycle.
        let keep = session
            .enter(|ctx| {
                let arr = ctx.array_with_capacity(2_000);
                for i in 0..2_000u32 {
                    let o = ctx.object();
                    ctx.set_index(arr, i, o).expect("set_index");
                }
                ctx.root(arr).expect("root")
            })
            .expect("seed live objects");
        session.collect_garbage();

        // Start a cycle, then allocate dead objects, ObjIds, and a 64 KiB typed array mid-cycle
        // with zero unroots and zero short-string arena activity (pure Yuasa floating garbage).
        session.vm_mut().gc_start_for_test();
        assert!(!session.vm().gc_is_idle());

        let payload = vec![0u8; 65536];
        session
            .enter(|ctx| {
                let _ = ctx.new_bytes(&payload);
                for _ in 0..500 {
                    let o = ctx.object();
                    assert!(ctx.object_id(o).is_some());
                }
            })
            .expect("enter mid-cycle floating garbage");
        assert!(!session.vm().gc_is_idle());

        let before = session.allocated_bytes();
        assert!(before.heap_payload >= 65536);

        session.trim_idle();

        let after = session.allocated_bytes();
        assert!(session.vm().gc_is_idle());
        let oids_cap = session
            .vm()
            .object_ids
            .borrow()
            .as_deref()
            .unwrap()
            .capacity();
        assert_eq!(
            oids_cap, 0,
            "mid-cycle floating garbage ObjIds must be collected and shrunk to 0, got {oids_cap}"
        );
        assert!(
            after.heap_payload + 65536 <= before.heap_payload,
            "mid-cycle floating garbage Uint8Array must be collected: before={before:?}, after={after:?}"
        );
        session
            .enter(|ctx| {
                let arr = ctx.get_root(keep).expect("seeded root survives trim_idle");
                assert_eq!(ctx.array_len(arr), Some(2_000));
            })
            .expect("verify seeded root");

        // 2. Same mid-cycle floating garbage, except the incremental cycle finishes to Phase::Idle
        //    *before* trim_idle() is called: floating flag must still trigger one Full cycle.
        session.vm_mut().gc_start_for_test();
        session
            .enter(|ctx| {
                let _ = ctx.new_bytes(&payload);
                for _ in 0..500 {
                    let o = ctx.object();
                    assert!(ctx.object_id(o).is_some());
                }
            })
            .expect("enter post-cycle floating garbage");
        while !session.vm().gc_is_idle() {
            session.gc_step();
        }
        let before_settled = session.allocated_bytes();
        assert!(before_settled.heap_payload >= 65536);
        session.trim_idle();
        let after_settled = session.allocated_bytes();
        assert_eq!(
            session
                .vm()
                .object_ids
                .borrow()
                .as_deref()
                .unwrap()
                .capacity(),
            0,
            "floating garbage surviving a finished cycle must still be collected by trim_idle()"
        );
        assert!(
            after_settled.heap_payload + 65536 <= before_settled.heap_payload,
            "post-cycle floating Uint8Array must be collected: before={before_settled:?}, after={after_settled:?}"
        );

        // 3. Mid-Sweep reference drop with zero allocations (no write barrier runs in Sweep):
        //    trim_idle() must still collect the dropped 64 KiB buffer.
        let holder = session
            .enter(|ctx| {
                let h = ctx.object();
                let b = ctx.new_bytes(&payload);
                ctx.set(h, "buf", b).expect("set buf");
                ctx.root(h).expect("root holder")
            })
            .expect("setup holder");
        session.collect_garbage();
        session.vm_mut().gc_start_for_test();
        while session.vm().heap.marking {
            let _ = session.vm_mut().gc_step_one_for_test();
        }
        assert!(!session.vm().gc_is_idle());
        let before_sweep_drop = session.allocated_bytes();
        session
            .enter(|ctx| {
                let h = ctx.get_root(holder).expect("holder");
                ctx.set(h, "buf", Val::undefined()).expect("clear buf");
            })
            .expect("drop during sweep");
        session.trim_idle();
        let after_sweep_drop = session.allocated_bytes();
        assert!(
            after_sweep_drop.heap_payload + 65536 <= before_sweep_drop.heap_payload,
            "mid-sweep zero-alloc reference drop must be collected: before={before_sweep_drop:?}, after={after_sweep_drop:?}"
        );

        // 4. Mid-Mark JS write to an already-traced (BLACK) object with zero allocations:
        //    trim_idle() must still collect the dropped 64 KiB buffer.
        let clear_fn = session
            .enter(|ctx| {
                let f = ctx
                    .eval_module(
                        r#"
                        const state = { buf: new Uint8Array(65536) };
                        return () => { state.buf = null; };
                        "#,
                        "black_drop.js",
                    )
                    .expect("eval black_drop");
                ctx.root(f).expect("root clear_fn")
            })
            .expect("setup black_drop");
        session.collect_garbage();
        session.vm_mut().gc_start_for_test();
        // Advance one marking step so the small closure + state object are traced BLACK while marking stays active.
        let _ = session.vm_mut().gc_step_one_for_test();
        let before_mark_drop = session.allocated_bytes();
        session
            .enter(|ctx| {
                let f = ctx.get_root(clear_fn).expect("clear_fn");
                let _ = ctx.call(f, Val::undefined(), &[]).expect("clear state.buf");
            })
            .expect("drop during mark");
        session.trim_idle();
        let after_mark_drop = session.allocated_bytes();
        assert!(
            after_mark_drop.heap_payload + 65536 <= before_mark_drop.heap_payload,
            "mid-mark black-object reference drop must be collected: before={before_mark_drop:?}, after={after_mark_drop:?}"
        );
        session.unroot(&[holder, clear_fn]);
        session.collect_garbage();

        // 5. Real enter() -> gc_live_exit() -> trim_idle() path (zero entries after gc_start):
        //    finishes in 1 cycle (no redundant second pass) while freeing the dead burst, and a
        //    follow-up idle trim_idle() runs 0 cycles.
        let stress = std::env::var_os("PSYCHOSCRIPT_GC_STRESS").is_some_and(|v| v == "1");
        if !stress {
            let cycles_before = session.vm().gc_cycles();
            session
                .enter(|ctx| {
                    let _ = ctx.new_bytes(&payload);
                    for _ in 0..2_000 {
                        let _ = ctx.object();
                    }
                })
                .expect("enter live-exit burst");
            assert!(!session.vm().gc_is_idle());
            let before_clean = session.allocated_bytes();
            assert!(before_clean.heap_payload >= 65536);
            session.trim_idle();
            let after_clean = session.allocated_bytes();
            assert_eq!(
                session.vm().gc_cycles(),
                cycles_before + 1,
                "clean enter()->gc_live_exit()->trim_idle() must finish in 1 cycle"
            );
            assert!(
                after_clean.heap_payload + 65536 <= before_clean.heap_payload,
                "single cycle must still collect dead burst: before={before_clean:?}, after={after_clean:?}"
            );
            session.trim_idle();
            assert_eq!(
                session.vm().gc_cycles(),
                cycles_before + 1,
                "settled idle trim_idle() must run 0 Mark+Sweep cycles"
            );
        }
    }

    #[test]
    fn generation_wraparound_disables_tail_truncation_and_never_revives_stale_handles() {
        let mut roots = LiveRoots::new();
        roots.min_gen = u32::MAX - 1;

        let r1 = roots.insert(Value::Num(1.0)).expect("r1");
        assert_eq!(r1.slot, 0);
        assert_eq!(r1.generation, u32::MAX - 1);

        roots.remove(r1);
        assert!(!roots.gen_wrapped);
        roots.trim_direct(0);
        assert_eq!(roots.pinned.len(), 0);
        assert_eq!(roots.min_gen, u32::MAX);

        let r2 = roots.insert(Value::Num(2.0)).expect("r2");
        assert_eq!(r2.slot, 0);
        assert_eq!(r2.generation, u32::MAX);
        assert!(roots.get(r1).is_none());
        assert!(roots.get(r2).is_some());

        // Removing at `u32::MAX` wraps generation to `1` and sets `gen_wrapped = true`.
        roots.remove(r2);
        assert!(roots.gen_wrapped);
        assert!(!roots.needs_pinned_tail_trim());
        roots.trim_direct(0);
        assert_eq!(
            roots.pinned.len(),
            1,
            "tail truncation must stop once any generation wraps"
        );

        let r3 = roots.insert(Value::Num(3.0)).expect("r3");
        assert_eq!(r3.slot, 0);
        assert_eq!(r3.generation, 1);
        assert!(roots.get(r1).is_none());
        assert!(roots.get(r2).is_none());
        assert!(roots.get(r3).is_some());

        // Verify the same wrap guard on `LiveStore`.
        let mut store = LiveStore {
            min_gen: u32::MAX,
            ..LiveStore::default()
        };
        store.fns.push(LocalFnSlot {
            generation: u32::MAX,
            func: None,
        });
        let (next, wrapped) = next_gen(store.fns[0].generation);
        assert_eq!((next, wrapped), (1, true));
        store.fns[0].generation = next;
        store.gen_wrapped = wrapped;
        assert!(!store.needs_fns_tail_trim());
        assert_eq!(store.trim_fns_tail(), 0);
        assert_eq!(store.fns.len(), 1);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn regexp_cache_shares_compiled_automaton_dedups_and_clears_on_trim_idle() {
        use std::collections::HashSet;
        use std::sync::Arc;

        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        let (root_a, root_b, root_c) = session
            .enter(|ctx| {
                let res = ctx
                    .eval_module(
                        r#"
                        function make() { return /foo_[0-9]+/g; }
                        const a = make();
                        const b = make();
                        const c = new RegExp("foo_[0-9]+", "g");
                        const m1 = a.exec("foo_1 foo_2");
                        return {
                            a,
                            b,
                            c,
                            distinct: a !== b && b !== c && a !== c,
                            aLast: a.lastIndex,
                            bLast: b.lastIndex,
                            cLast: c.lastIndex,
                            m1: m1 ? m1[0] : "",
                        };
                        "#,
                        "re_cache.js",
                    )
                    .expect("eval re_cache");
                assert_eq!(ctx.get(res, "distinct").unwrap().as_bool(), Some(true));
                assert_eq!(ctx.get(res, "aLast").unwrap().as_f64(), Some(5.0));
                assert_eq!(ctx.get(res, "bLast").unwrap().as_f64(), Some(0.0));
                assert_eq!(ctx.get(res, "cLast").unwrap().as_f64(), Some(0.0));
                let m1 = ctx.get(res, "m1").unwrap();
                assert_eq!(ctx.text(m1).as_deref(), Some("foo_1"));
                let va = ctx.get(res, "a").unwrap();
                let vb = ctx.get(res, "b").unwrap();
                let vc = ctx.get(res, "c").unwrap();
                let a = ctx.root(va).expect("root a");
                let b = ctx.root(vb).expect("root b");
                let c = ctx.root(vc).expect("root c");
                (a, b, c)
            })
            .expect("enter re_cache");

        {
            let vm = session.vm();
            let live = vm.live.as_deref().unwrap();
            let id_a = live.get(root_a).unwrap().as_obj().unwrap();
            let id_b = live.get(root_b).unwrap().as_obj().unwrap();
            let id_c = live.get(root_c).unwrap().as_obj().unwrap();
            assert_ne!(id_a, id_b);
            assert_ne!(id_b, id_c);
            let Kind::RegExp(ra) = &vm.heap[id_a as usize].kind else {
                panic!("expected RegExp for a");
            };
            let Kind::RegExp(rb) = &vm.heap[id_b as usize].kind else {
                panic!("expected RegExp for b");
            };
            let Kind::RegExp(rc) = &vm.heap[id_c as usize].kind else {
                panic!("expected RegExp for c");
            };
            assert!(Arc::ptr_eq(&ra.compiled, &rb.compiled));
            assert!(Arc::ptr_eq(&ra.compiled, &rc.compiled));
            let cache = vm.regexp_cache.as_deref().expect("regexp cache");
            assert_eq!(cache.len(), 1);

            let mut dedup = HashSet::new();
            let _ = session.allocated_bytes_dedup(&mut dedup);
            let ptr = Arc::as_ptr(&ra.compiled) as usize;
            assert!(dedup.contains(&ptr));
            assert_eq!(
                crate::mem_stats::compiled_regexp_bytes(&rb.compiled, &mut dedup),
                0
            );

            let mut fresh = HashSet::new();
            let first = crate::mem_stats::compiled_regexp_bytes(&ra.compiled, &mut fresh);
            let second = crate::mem_stats::compiled_regexp_bytes(&rb.compiled, &mut fresh);
            assert!(first > 0);
            assert_eq!(second, 0);
        }

        session.trim_idle();
        assert!(session.vm().regexp_cache.is_none());

        session
            .enter(|ctx| {
                let re_a = ctx.get_root(root_a).expect("re_a");
                ctx.set_global("reA", re_a).expect("set reA");
                let ok = ctx
                    .eval_module(
                        r#"
                        reA.lastIndex = 0;
                        const m = reA.exec("bar foo_42 baz");
                        return m ? m[0] : "";
                        "#,
                        "re_after_trim.js",
                    )
                    .expect("eval after trim");
                assert_eq!(ctx.text(ok).as_deref(), Some("foo_42"));
            })
            .expect("enter after trim");

        // Verify cache eviction past 64 distinct patterns and > 4 KiB pattern bypass.
        session
            .enter(|ctx| {
                let res = ctx
                    .eval_module(
                        r#"
                        for (let i = 0; i < 70; i++) {
                            const r = new RegExp("pat_" + i, "g");
                            if (!r.test("pat_" + i)) throw new Error("match " + i);
                        }
                        return true;
                        "#,
                        "re_evict.js",
                    )
                    .expect("eval re_evict");
                assert_eq!(res.as_bool(), Some(true));
            })
            .expect("enter re_evict");
        let after_evict = session.vm().regexp_cache.as_deref().expect("cache").len();
        assert!(after_evict <= 64, "cache exceeded limit: {after_evict}");

        session.trim_idle();
        assert!(session.vm().regexp_cache.is_none());

        session
            .enter(|ctx| {
                let res = ctx
                    .eval_module(
                        r#"
                        const big = "a".repeat(5000);
                        const r = new RegExp(big);
                        return r.test(big);
                        "#,
                        "re_big.js",
                    )
                    .expect("eval re_big");
                assert_eq!(res.as_bool(), Some(true));
            })
            .expect("enter re_big");
        assert!(
            session.vm().regexp_cache.is_none(),
            "patterns > 4096 bytes must bypass RegExpCache"
        );

        session.unroot(&[root_a, root_b, root_c]);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn host_ctx_pre_sized_constructors_and_o1_array_len() {
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        let (obj_root, arr_root) = session
            .enter(|ctx| {
                let obj = ctx.object_with_capacity(8);
                let arr = ctx.array_with_capacity(16);
                assert_eq!(ctx.array_len(arr), Some(0));
                assert_eq!(ctx.array_len(obj), None);
                assert_eq!(ctx.array_len(Val::num(1.0)), None);
                assert_eq!(ctx.array_len(Val::token(7)), None);
                (ctx.root(obj).expect("obj"), ctx.root(arr).expect("arr"))
            })
            .expect("enter pre-sized");

        let (obj_id, obj_cap, arr_id, arr_cap) = {
            let vm = session.vm();
            let live = vm.live.as_deref().unwrap();
            let obj_id = live.get(obj_root).unwrap().as_obj().unwrap();
            let arr_id = live.get(arr_root).unwrap().as_obj().unwrap();
            let obj_cap = vm.heap[obj_id as usize].props.capacity();
            assert!(obj_cap >= 8, "expected props capacity >= 8, got {obj_cap}");
            let Kind::Array(items) = &vm.heap[arr_id as usize].kind else {
                panic!("expected Array");
            };
            assert!(items.is_empty());
            assert!(items.capacity() >= 16);
            (obj_id, obj_cap, arr_id, items.capacity())
        };

        session
            .enter(|ctx| {
                let obj = ctx.get_root(obj_root).expect("obj");
                let arr = ctx.get_root(arr_root).expect("arr");
                for i in 0..8usize {
                    let key = format!("k{i}");
                    ctx.set(obj, &key, Val::num(i as f64)).expect("set prop");
                }
                for i in 0..16usize {
                    assert!(ctx.array_push(arr, Val::num(i as f64)).unwrap());
                }
                assert_eq!(ctx.array_len(arr), Some(16));

                let dense = ctx
                    .eval_module("return [10, 20, 30];", "dense.js")
                    .expect("dense");
                assert_eq!(ctx.array_len(dense), Some(3));

                let sparse = ctx
                    .eval_module("const a = []; a[10000000] = 1; return a;", "sparse.js")
                    .expect("sparse");
                assert_eq!(ctx.array_len(sparse), None);
                assert_eq!(
                    ctx.get(sparse, "length").unwrap().as_f64(),
                    Some(10_000_001.0)
                );
            })
            .expect("enter fill");

        {
            let vm = session.vm();
            assert_eq!(vm.heap[obj_id as usize].props.len(&vm.shapes), 8);
            assert_eq!(vm.heap[obj_id as usize].props.capacity(), obj_cap);
            let Kind::Array(items) = &vm.heap[arr_id as usize].kind else {
                panic!("expected Array");
            };
            assert_eq!(items.len(), 16);
            assert_eq!(items.capacity(), arr_cap);
        }

        // Untrusted / huge capacities clamp safely instead of aborting.
        session
            .enter(|ctx| {
                let o = ctx.object_with_capacity(usize::MAX);
                let a = ctx.array_with_capacity(usize::MAX);
                assert_eq!(ctx.array_len(a), Some(0));
                ctx.set(o, "ok", Val::bool(true)).expect("set clamped");
                assert_eq!(ctx.get(o, "ok").unwrap().as_bool(), Some(true));
            })
            .expect("enter clamped");

        session.unroot(&[obj_root, arr_root]);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn opaque_token_round_trip_js_semantics_gc_safety_and_snapshot_rejection() {
        use crate::{HostFunction, HostValue};

        let payloads = [0u64, 1, 0x1234_5678_9abc, crate::TOKEN_MASK];
        for p in payloads {
            let v = Val::token(p);
            assert_eq!(v.as_token(), Some(p));
            assert_eq!(Val::try_token(p).and_then(|t| t.as_token()), Some(p));
            assert_eq!(HostValue::try_token(p).and_then(|t| t.as_token()), Some(p));
        }
        assert!(Val::try_token(crate::TOKEN_MASK + 1).is_none());
        assert!(HostValue::try_token(crate::TOKEN_MASK + 1).is_none());
        assert_eq!(Val::token(u64::MAX).as_token(), Some(crate::TOKEN_MASK));
        assert_eq!(
            HostValue::token(u64::MAX).as_token(),
            Some(crate::TOKEN_MASK)
        );
        assert_eq!(Val::undefined().as_token(), None);
        assert_eq!(Val::null().as_token(), None);
        assert_eq!(Val::num(1.0).as_token(), None);

        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        let arr_root = session
            .enter(|ctx| {
                let arr = ctx.array_with_capacity(payloads.len());
                ctx.root(arr).expect("root arr")
            })
            .expect("enter alloc arr");

        let heap_before = session.vm().heap.len();
        session
            .enter(|ctx| {
                let arr = ctx.get_root(arr_root).expect("arr");
                for (i, &p) in payloads.iter().enumerate() {
                    let tok = Val::token(p);
                    assert_eq!(ctx.type_of(tok), "object");
                    assert!(ctx.array_push(arr, tok).unwrap());
                    let back = ctx.get_index(arr, i as u32).expect("get_index");
                    assert_eq!(back.as_token(), Some(p));
                }
            })
            .expect("enter push tokens");
        assert_eq!(
            session.vm().heap.len(),
            heap_before,
            "creating and storing tokens must allocate zero heap slots"
        );

        session
            .enter(|ctx| {
                ctx.set_global("tokA", Val::token(0x1234_5678_9abc))
                    .expect("tokA");
                ctx.set_global("tokA2", Val::token(0x1234_5678_9abc))
                    .expect("tokA2");
                ctx.set_global("tokB", Val::token(crate::value::TOKEN_MASK))
                    .expect("tokB");
                ctx.set_global("tokZero", Val::token(0)).expect("tokZero");

                let ok = ctx
                    .eval_module(
                        r#"
                        if (typeof tokA !== "object") throw new Error("typeof");
                        if (!Boolean(tokA) || !Boolean(tokZero)) throw new Error("truthy");
                        if (!(tokA === tokA2)) throw new Error("strict eq same");
                        if (tokA === tokB || tokA === tokZero) throw new Error("strict eq diff");
                        if (!(tokA !== tokB)) throw new Error("strict ne");
                        if (!(tokA == tokA2)) throw new Error("loose eq same");
                        if (tokA == tokB || tokA == null) throw new Error("loose eq diff");
                        if (!(tokA == "[object Object]")) throw new Error("loose eq str");
                        if (tokA + 1 !== "[object Object]1") throw new Error("tok + 1");
                        if (!(tokA < "z")) throw new Error("tok < z");
                        if (!Object.is(tokA, tokA2) || Object.is(tokA, tokB)) {
                            throw new Error("Object.is");
                        }
                        if (String(tokA) !== "[object Object]") throw new Error("String()");
                        if (tokA.toString() !== "[object Object]") throw new Error("toString()");
                        if (!(tokA instanceof Object)) throw new Error("instanceof Object");
                        if (tokA instanceof Array) throw new Error("instanceof Array");
                        if (!Object.prototype.isPrototypeOf(tokA)) {
                            throw new Error("isPrototypeOf");
                        }
                        if (Object(tokA) !== tokA) throw new Error("Object(tok)");
                        if (delete tokA.x !== true) throw new Error("delete tok.x");
                        if (Object.keys(tokA).length !== 0) throw new Error("Object.keys");
                        if (Object.getOwnPropertyNames(tokA).length !== 0) {
                            throw new Error("getOwnPropertyNames");
                        }
                        if (Object.isExtensible(tokA)) throw new Error("isExtensible");
                        if (!Object.isFrozen(tokA) || !Object.isSealed(tokA)) {
                            throw new Error("frozen/sealed");
                        }
                        let threw = false;
                        try {
                            tokA.x = 1;
                        } catch (e) {
                            threw = e instanceof TypeError;
                        }
                        if (!threw) throw new Error("write must throw TypeError");
                        let setterThis = null;
                        let setterVal = null;
                        Object.defineProperty(Object.prototype, "__tokAcc", {
                            configurable: true,
                            get() { return this; },
                            set(v) { setterThis = this; setterVal = v; },
                        });
                        try {
                            if (tokA.__tokAcc !== tokA) throw new Error("inherited getter");
                            tokA.__tokAcc = 123;
                            if (setterThis !== tokA || setterVal !== 123) {
                                throw new Error("inherited setter");
                            }
                        } finally {
                            delete Object.prototype.__tokAcc;
                        }
                        let cloneThrew = false;
                        try {
                            structuredClone(tokA);
                        } catch (e) {
                            cloneThrew = e instanceof TypeError
                                && String(e).includes("DataCloneError");
                        }
                        if (!cloneThrew) throw new Error("structuredClone must throw");
                        const wm = new WeakMap();
                        const holder = {};
                        wm.set(holder, tokA);
                        if (wm.get(holder) !== tokA) throw new Error("WeakMap value");
                        let wmThrew = false;
                        try {
                            wm.set(tokA, 1);
                        } catch (e) {
                            wmThrew = e instanceof TypeError
                                && String(e).includes("opaque host token");
                        }
                        if (!wmThrew) throw new Error("WeakMap key must throw");
                        const ws = new WeakSet();
                        let wsThrew = false;
                        try {
                            ws.add(tokA);
                        } catch (e) {
                            wsThrew = e instanceof TypeError
                                && String(e).includes("opaque host token");
                        }
                        if (!wsThrew) throw new Error("WeakSet key must throw");
                        if (JSON.stringify(tokA) !== "{}") throw new Error("JSON.stringify");
                        if (JSON.stringify({ t: tokA }) !== '{"t":{}}') {
                            throw new Error("JSON.stringify nested");
                        }
                        const slowJson = JSON.stringify({ t: tokA }, (_k, v) => v, 2);
                        if (slowJson !== '{\n  "t": {}\n}') {
                            throw new Error("JSON.stringify slow: " + slowJson);
                        }
                        const m = new Map([[tokA, 77]]);
                        if (m.get(tokA2) !== 77) throw new Error("Map lookup");
                        const s = new Set([tokB]);
                        if (!s.has(tokB)) throw new Error("Set lookup");
                        return true;
                        "#,
                        "token_semantics.js",
                    )
                    .expect("eval token semantics");
                assert_eq!(ok.as_bool(), Some(true));

                for _ in 0..512 {
                    let _ = ctx.object();
                }
            })
            .expect("enter token semantics");

        session.collect_garbage();
        session.trim_idle();

        session
            .enter(|ctx| {
                assert_eq!(
                    ctx.get_global("tokA").unwrap().as_token(),
                    Some(0x1234_5678_9abc)
                );
                let tok_b = ctx.get_global("tokB").unwrap().as_token();
                assert_eq!(tok_b, Some(crate::value::TOKEN_MASK));
                assert_eq!(ctx.get_global("tokZero").unwrap().as_token(), Some(0));
                let arr = ctx.get_root(arr_root).expect("arr");
                for (i, &p) in payloads.iter().enumerate() {
                    assert_eq!(ctx.get_index(arr, i as u32).unwrap().as_token(), Some(p));
                }
            })
            .expect("enter after gc");
        session.unroot(&[arr_root]);

        let snap_rt = Runtime::make().globals(|_| {
            [
                (
                    "makeToken",
                    HostFunction::direct(|_, _| Ok(Val::token(0xdead_beef_cafe))),
                ),
                (
                    "echoToken",
                    HostFunction::new(|args, _| {
                        let v = args.into_iter().next().unwrap_or(HostValue::Undefined);
                        assert_eq!(v.as_token(), Some(0xdead_beef_cafe));
                        v
                    }),
                ),
            ]
        });
        let src = r#"
            const tok = makeToken();
            const back = echoToken(tok);
            if (tok !== back) throw new Error("mismatch");
            return { tok };
        "#;
        let (s, started) = snap_rt.session(src, &ProgramOptions::new());
        assert!(started.result.is_ok(), "session start failed: {started:?}");
        let saved = s.save();
        let err = saved.expect_err("snapshot must reject Value::Token");
        assert!(
            err.message.contains("token"),
            "unexpected snapshot rejection message: {}",
            err.message
        );
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn live_exit_shrinks_burst_to_live_exit_budget_and_keeps_regexp_cache_warm() {
        let stress = std::env::var_os("PSYCHOSCRIPT_GC_STRESS").is_some_and(|v| v == "1");
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        // Warm `RegExpCache` and `spare_frames`, spike dynamic property keys, pin ~500 live
        // objects in chunk 0, spike `ObjIds`, and allocate a >12,000-object + 5,000-string
        // startup/render burst. Run `eval_module` first so its static module strings sit at the
        // base of `atoms.bufs` rather than pinning the dead burst tail.
        let keep_root = session
            .enter(|ctx| {
                let re_ok = ctx
                    .eval_module(
                        r#"
                        function rec(n) { return n <= 0 ? 0 : rec(n - 1) + 1; }
                        rec(8);
                        const re = /live_exit_[0-9]+/g;
                        const m = re.exec("live_exit_42");
                        const tmp = {};
                        for (let i = 0; i < 1500; i++) tmp["burst_key_" + i] = i;
                        return m ? m[0] : "";
                        "#,
                        "live_exit_burst.js",
                    )
                    .expect("eval burst");
                assert_eq!(ctx.text(re_ok).as_deref(), Some("live_exit_42"));

                let keep = ctx.array_with_capacity(500);
                for i in 0..500u32 {
                    let o = ctx.object();
                    ctx.set_index(keep, i, o).expect("set_index keep");
                }
                let root = ctx.root(keep).expect("root keep");

                for _ in 0..500 {
                    let o = ctx.object();
                    assert!(ctx.object_id(o).is_some());
                }
                for _ in 0..12_000 {
                    let _ = ctx.object();
                }
                for i in 0..5_000u32 {
                    let _ = ctx.string(&format!("burst_str_{i}"));
                }
                root
            })
            .expect("enter startup burst");

        let peak_chunks = session.vm().heap.chunk_count();
        let peak_bytes = session.allocated_bytes();
        if !stress {
            assert!(
                peak_chunks >= 12,
                "expected >12,000-object burst to span >= 12 chunks, got {peak_chunks}"
            );

            // Settle the incremental `LiveExit` cycle across quiet `LiveSession::enter` exits.
            for _ in 0..128 {
                if session.vm().gc_is_idle() {
                    break;
                }
                session.enter(|_| {}).expect("settle live exit");
            }
            assert!(session.vm().gc_is_idle());

            let settled_chunks = session.vm().heap.chunk_count();
            let settled_bytes = session.allocated_bytes();
            assert!(
                (2..=3).contains(&settled_chunks),
                "LiveExit must shrink burst to 2–3 chunks (retaining active headroom), got {settled_chunks}"
            );
            assert!(
                settled_bytes.heap_chunks < peak_bytes.heap_chunks,
                "LiveExit must reduce heap_chunks bytes: peak={}, settled={}",
                peak_bytes.heap_chunks,
                settled_bytes.heap_chunks
            );
            assert!(
                settled_bytes.total() < peak_bytes.total(),
                "LiveExit must reduce total allocated_bytes: peak={}, settled={}",
                peak_bytes.total(),
                settled_bytes.total()
            );
            let vm = session.vm();
            assert!(
                vm.atoms.bufs.capacity() <= 1024,
                "LiveExit must shrink delta bufs to <= 1024, got {}",
                vm.atoms.bufs.capacity()
            );
            assert!(
                vm.atoms.atom_str.capacity() <= 1024,
                "LiveExit must shrink delta atom_str to <= 1024, got {}",
                vm.atoms.atom_str.capacity()
            );
            assert!(
                vm.atoms.map.capacity() <= 128,
                "LiveExit must shrink from_base delta map to <= 128, got {}",
                vm.atoms.map.capacity()
            );
            let oids_cap = vm.object_ids.borrow().as_deref().unwrap().capacity();
            assert!(
                oids_cap <= 64,
                "LiveExit must tighten ObjIds to <= 64, got {oids_cap}"
            );
            assert!(
                !vm.spare_frames.is_empty() && vm.spare_frames.capacity() > 0,
                "spare_frames must remain warm across LiveExit"
            );
        }

        // `RegExpCache` and `spare_frames` stay warm across `LiveExit` and clear on `trim_idle()`.
        assert!(
            session
                .vm()
                .regexp_cache
                .as_deref()
                .is_some_and(|c| c.len() == 1),
            "RegExpCache must remain warm across LiveExit"
        );
        session.trim_idle();
        assert!(
            session.vm().regexp_cache.is_none(),
            "trim_idle() must still clear RegExpCache"
        );
        assert_eq!(session.vm().spare_frames.len(), 0);
        assert_eq!(session.vm().spare_frames.capacity(), 0);
        let oids_cap_after = session
            .vm()
            .object_ids
            .borrow()
            .as_deref()
            .unwrap()
            .capacity();
        assert_eq!(oids_cap_after, 0);
        session.unroot(&[keep_root]);
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn live_exit_steady_turns_do_not_thrash_chunks() {
        let stress = std::env::var_os("PSYCHOSCRIPT_GC_STRESS").is_some_and(|v| v == "1");
        if stress {
            return;
        }
        let rt = Runtime::make();
        let mut session = rt
            .live_session("undefined;", &ProgramOptions::new())
            .expect("live session");

        // Pin ~500 live objects in chunk 0.
        let keep_root = session
            .enter(|ctx| {
                let keep = ctx.array_with_capacity(500);
                for i in 0..500u32 {
                    let o = ctx.object();
                    ctx.set_index(keep, i, o).expect("set_index steady keep");
                }
                ctx.root(keep).expect("root keep")
            })
            .expect("enter steady setup");

        // Warm up with 8 object-only turns of 300 temporary objects (zero string padding) so the
        // first `LiveExit` cycle completes and establishes the steady-state free list.
        for _ in 0..8 {
            session
                .enter(|ctx| {
                    for _ in 0..300 {
                        let _ = ctx.object();
                    }
                })
                .expect("warmup turn");
        }
        let steady_chunks = session.vm().heap.chunk_count();
        let steady_chunk_bytes = session.allocated_bytes().heap_chunks;
        assert!(
            (2..=3).contains(&steady_chunks),
            "steady 300-object turns must stay within 2–3 chunks, got {steady_chunks}"
        );

        // 30 consecutive object-only steady turns (300 temporary objects each, zero string
        // padding) must keep chunk count and `heap_chunks` bytes flat with zero reallocations.
        for turn in 0..30 {
            session
                .enter(|ctx| {
                    for _ in 0..300 {
                        let _ = ctx.object();
                    }
                })
                .expect("steady turn");
            assert_eq!(
                session.vm().heap.chunk_count(),
                steady_chunks,
                "steady turn {turn} must not allocate or drop chunks"
            );
            assert_eq!(
                session.allocated_bytes().heap_chunks,
                steady_chunk_bytes,
                "steady turn {turn} must not change heap_chunks bytes"
            );
        }

        // A 12,000-object burst grows to >= 12 chunks, settles back to 2–3 chunks on `LiveExit`,
        // and leaves enough free headroom that the following 300-object turn allocates zero chunks.
        session
            .enter(|ctx| {
                for _ in 0..12_000 {
                    let _ = ctx.object();
                }
            })
            .expect("enter 12k burst");
        assert!(
            session.vm().heap.chunk_count() >= 12,
            "expected 12k burst to reach >= 12 chunks, got {}",
            session.vm().heap.chunk_count()
        );
        for _ in 0..128 {
            if session.vm().gc_is_idle() {
                break;
            }
            session.enter(|_| {}).expect("settle 12k burst");
        }
        assert!(session.vm().gc_is_idle());
        let after_burst_chunks = session.vm().heap.chunk_count();
        let after_burst_bytes = session.allocated_bytes().heap_chunks;
        assert!(
            (2..=3).contains(&after_burst_chunks),
            "12k burst must shrink back to 2–3 chunks on LiveExit, got {after_burst_chunks}"
        );
        session
            .enter(|ctx| {
                for _ in 0..300 {
                    let _ = ctx.object();
                }
            })
            .expect("post-burst steady turn");
        assert_eq!(
            session.vm().heap.chunk_count(),
            after_burst_chunks,
            "post-burst 300-object turn must reuse retained LiveExit headroom without allocating a new chunk"
        );
        assert_eq!(session.allocated_bytes().heap_chunks, after_burst_bytes);

        session.unroot(&[keep_root]);
    }

    #[test]
    fn start_boot_only_runs_without_source_compilation() {
        let rt = Runtime::make();
        let mut session =
            LiveSession::start_boot_only(&rt, &ProgramOptions::new()).expect("start_boot_only");
        session
            .enter(|ctx| {
                let obj = ctx.object();
                ctx.set(obj, "n", Val::num(42.0)).unwrap();
                assert_eq!(ctx.get(obj, "n").unwrap().as_f64(), Some(42.0));
            })
            .expect("enter");
    }
}
