//! Scripts that wait for a host call. [`HostCtx::suspend`] parks the script's frames in the heap once the call that
//! asked for it returns, as an `await` does, and [`HostCtx::resume`] runs them on with the call's result. No native
//! stack is kept meanwhile, so nothing the host has borrowed or locked is held either.

use rustc_hash::FxHashMap;

use crate::bytecode::Op;
use crate::live_session::Waiting;
use crate::session::{HostCtx, Val};
use crate::value::{Id, Value};
use crate::vm::{FrameKind, Vm};

#[derive(Default)]
pub(crate) struct State {
    /// The entry whose result its caller has no use for.
    detached: Option<Entry>,
    /// The entry whose frames were just parked.
    parked: Option<u64>,
    /// The next call of a host object is a `Call` instruction's.
    direct: bool,
    call: Option<Call>,
    ended: Option<Call>,
    last: u64,
    waits: FxHashMap<u64, Wait>,
}

#[derive(Clone, Copy)]
struct Entry {
    base: usize,
    id: u64,
}

#[derive(Clone, Copy)]
struct Wait {
    /// What its frames are parked with.
    coroutine: u32,
    entry: Option<u64>,
}

/// How far a function got that may wait.
pub enum Detached<'a> {
    Ended(Val<'a>),
    /// It goes on with [`HostCtx::resume`], which tells of its end under this number.
    Waits(u64),
}

/// What became of a script that went on.
pub struct Resumed<'a> {
    /// The number [`HostCtx::call_detached`] gave the function, unless only an async one inside it waited.
    pub entry: Option<u64>,
    pub outcome: Result<Detached<'a>, Val<'a>>,
}

/// A call instruction's call of a host object.
pub(crate) struct Call {
    frames: usize,
    wait: Option<u64>,
}

/// Calls a host object for the call instruction, and asks the loop to park the frames when the call suspended them.
pub(crate) fn call_host_object(vm: &mut Vm, id: Id, fpos: usize, argc: usize) -> Result<bool, Value> {
    if let Some(live) = &mut vm.live {
        live.suspension.direct = true;
    }
    let result = vm.call_native_dispatch(crate::host_object::call_host_object, id, fpos, argc);
    let ended = vm.live.as_mut().and_then(|l| l.suspension.ended.take()).and_then(|call| call.wait);
    let Some(wait) = ended else {
        return result;
    };
    if let Err(e) = result {
        vm.forget_wait(wait);
        return Err(e);
    }
    let state = &mut vm.live.as_mut().expect("live").suspension;
    let Some(&Wait { coroutine, entry }) = state.waits.get(&wait) else {
        return result;
    };
    state.parked = entry;
    // What it waits for takes the place of the result.
    vm.stack.pop();
    vm.park = true;
    vm.park_coroutine = coroutine;
    Ok(true)
}

/// Notes who calls the host object; the caller gives what this returns to [`leave_call`].
pub(crate) fn enter_call(vm: &mut Vm) -> Option<Call> {
    let frames = vm.frames.len();
    let state = &mut vm.live.as_mut()?.suspension;
    let call = std::mem::take(&mut state.direct).then_some(Call { frames, wait: None });
    std::mem::replace(&mut state.call, call)
}

pub(crate) fn leave_call(vm: &mut Vm, outer: Option<Call>) {
    if let Some(live) = &mut vm.live {
        live.suspension.ended = std::mem::replace(&mut live.suspension.call, outer);
    }
}

impl Vm {
    /// Whether the host can leave the running host call's frames, and those of which entry. `None` in there is an
    /// async function's.
    fn waits_for(&self) -> Option<Option<u64>> {
        let state = &self.live.as_ref()?.suspension;
        let call = state.call.as_ref()?;
        if call.frames != self.frames.len() || call.wait.is_some() {
            return None;
        }
        let top = self.frames.last()?;
        let calls = matches!(top.func.code.get(top.pc.checked_sub(1)?), Some(Op::Call(_) | Op::CallSpread));
        if !calls || matches!(top.kind, FrameKind::Native(..)) {
            return None;
        }
        let first = self.frames.iter().rposition(|f| f.is_base || matches!(f.kind, FrameKind::Async(_)))?;
        let entry = state.detached.filter(|e| e.base == first && matches!(self.frames[first].kind, FrameKind::Normal));
        Some(entry.map(|e| e.id))
    }

    fn suspendable(&mut self) -> Option<Wait> {
        let entry = self.waits_for()?;
        if entry.is_none() {
            return Some(Wait { coroutine: self.parkable()?, entry });
        }
        let first = self.live.as_ref()?.suspension.detached?.base;
        self.retain_scope(self.frames[first].base);
        Some(Wait { coroutine: self.new_coroutine(None), entry })
    }

    /// Lets go of the frames of a wait nobody can end any more.
    pub(crate) fn forget_wait(&mut self, wait: u64) {
        let state = self.live.as_mut().map(|l| &mut l.suspension);
        if let Some(w) = state.and_then(|s| s.waits.remove(&wait)) {
            self.free_coroutine(w.coroutine);
        }
    }
}

impl<'a> HostCtx<'a> {
    /// Calls a function whose result the caller has no use for. Until it ends, a host call the function makes may
    /// [`suspend`](Self::suspend) it, and the function goes on later.
    pub fn call_detached(&mut self, f: Val<'a>, this: Val<'a>, args: &[Val<'a>]) -> Result<Detached<'a>, Val<'a>> {
        let vm = self.vm_mut();
        let base = vm.frames.len();
        let Some(live) = &mut vm.live else { return self.call(f, this, args).map(Detached::Ended) };
        live.suspension.last += 1;
        let id = live.suspension.last;
        let outer = live.suspension.detached.replace(Entry { base, id });
        let r = self.call(f, this, args);
        self.leave(outer, Some(id), r)
    }

    fn leave(
        &mut self,
        outer: Option<Entry>,
        entry: Option<u64>,
        r: Result<Val<'a>, Val<'a>>,
    ) -> Result<Detached<'a>, Val<'a>> {
        let state = self.vm_mut().live.as_mut().map(|l| &mut l.suspension);
        let parked = state.and_then(|s| {
            s.detached = outer;
            s.parked.take_if(|p| Some(*p) == entry)
        });
        r.map(|v| parked.map_or(Detached::Ended(v), Detached::Waits))
    }

    /// Whether [`suspend`](Self::suspend) can have the function wait that the host started with
    /// [`call_detached`](Self::call_detached).
    pub fn can_suspend(&self) -> bool {
        self.vm().waits_for().flatten().is_some()
    }

    /// Has the script wait for the outcome of the host object's call that runs now. Its frames are put aside when
    /// that call returns, whatever it returns, and [`resume`](Self::resume) gives them the result.
    ///
    /// Everything up to the nearest async function waits, or up to where the host entered with
    /// [`call_detached`](Self::call_detached). `None` when that isn't possible: the host needs the result of the
    /// function it called, a built-in or the host stands between, or it wasn't a script that made the call.
    pub fn suspend(&mut self) -> Option<Waiting> {
        let vm = self.vm_mut();
        let wait = vm.suspendable()?;
        let live = vm.live.as_mut()?;
        let state = &mut live.suspension;
        state.last += 1;
        let id = state.last;
        state.waits.insert(id, wait);
        state.call.as_mut()?.wait = Some(id);
        Some(Waiting::new(live, id))
    }

    /// Goes on with a script that waits, with what the call returns or throws. Gives what became of it, or `None` when it didn't run: it went on before, was let go, or the call that suspended it hasn't returned yet.
    pub fn resume(&mut self, waiting: &Waiting, outcome: Result<Val<'a>, Val<'a>>) -> Option<Resumed<'a>> {
        let vm = self.vm_mut();
        let state = &vm.live.as_ref()?.suspension;
        if vm.fatal.is_some() || vm.live.as_ref()?.live_id != waiting.live_id {
            return None;
        }
        let Wait { coroutine: c, entry } = *state.waits.get(&waiting.id)?;
        let first = vm.frames.len();
        if !vm.restore_coroutine(c) {
            return None;
        }
        vm.live.as_mut()?.suspension.waits.remove(&waiting.id);
        // An async function keeps its own until it ends.
        if !matches!(vm.frames[first].kind, FrameKind::Async(_)) {
            vm.free_coroutine(c);
        }
        Some(Resumed { entry, outcome: self.run_restored(first, entry, outcome) })
    }

    /// Lets go of all scripts that wait, so that none goes on.
    pub fn forget_waiting(&mut self) {
        let vm = self.vm_mut();
        let Some(live) = &vm.live else { return };
        let all: Vec<u64> = live.suspension.waits.keys().copied().collect();
        for wait in all {
            vm.forget_wait(wait);
        }
    }

    fn run_restored(
        &mut self,
        base: usize,
        entry: Option<u64>,
        outcome: Result<Val<'a>, Val<'a>>,
    ) -> Result<Detached<'a>, Val<'a>> {
        let span = self.span.take();
        let vm = self.vm_mut();
        vm.end_host_span(span);
        let entered = entry.map(|id| Entry { base, id });
        let outer = vm.live.as_mut().and_then(|l| std::mem::replace(&mut l.suspension.detached, entered));
        vm.native_depth += 1;
        let r = vm.go_on(outcome.map(|v| v.v()).map_err(|e| e.v()));
        vm.native_depth -= 1;
        self.span = self.vm_mut().host_span();
        let r = r.map(Val::of).map_err(|e| self.failure(e));
        self.leave(outer, entry, r)
    }
}
