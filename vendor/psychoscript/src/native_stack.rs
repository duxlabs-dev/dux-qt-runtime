//! The native stack this thread is on: how much of it calls may still use, and another one once that is little. The VM
//! and its host share this, as the calls of both lie on the same stack.

use std::cell::Cell;

/// What must be left to go on. It has to hold all that runs between two looks at it, unoptimized.
pub(crate) const ENOUGH: usize = 192 << 10;
const SIZE: usize = 8 << 20;
/// Of a stack made here, for the last call and the unwinding of its error.
const RESERVE: usize = 256 << 10;

/// An address near the start of a stack, and how far from there calls may go.
#[derive(Clone, Copy)]
pub(crate) struct Room {
    pub base: usize,
    pub budget: usize,
}

impl Room {
    fn left(self) -> usize {
        // Miri's locals have unrelated addresses.
        if cfg!(miri) {
            return usize::MAX;
        }
        self.budget.saturating_sub(self.base.abs_diff(here()))
    }
}

thread_local! {
    static CURRENT: Cell<Option<Room>> = const { Cell::new(None) };
}

/// Puts back what was current.
struct Within(Option<Room>);

impl Within {
    fn new(room: Room) -> Self {
        Self(CURRENT.replace(Some(room)))
    }
}

impl Drop for Within {
    fn drop(&mut self) {
        CURRENT.set(self.0);
    }
}

#[inline(always)]
fn here() -> usize {
    let probe = 0u8;
    &probe as *const u8 as usize
}

pub(crate) fn current() -> Option<Room> {
    CURRENT.get()
}

/// Runs `f` with the room on this stack: what an outer call noted, or else `budget` from here.
pub(crate) fn enter<R>(budget: usize, f: impl FnOnce(Room) -> R) -> R {
    if let Some(room) = current() {
        return f(room);
    }
    let room = Room {
        base: here(),
        budget,
    };
    let _within = Within::new(room);
    f(room)
}

/// Runs `f` on a stack of its own. Gives it back if there is no memory for one, or no way to change stacks here.
#[cold]
#[inline(never)]
pub(crate) fn grow<R, F: FnOnce(Room) -> R>(f: F) -> Result<R, F> {
    let Some(stack) = switch::stack(SIZE) else {
        return Err(f);
    };
    Ok(switch::run_on(stack, || {
        let room = Room {
            base: here(),
            budget: SIZE - RESERVE,
        };
        let _within = Within::new(room);
        f(room)
    }))
}

/// Runs `f`, which may call into JavaScript or itself again, with enough native stack: on another one if little of
/// this one is left. The outermost call may use `budget` of the thread's. None if the stack is spent and no other is
/// to be had.
pub fn with_stack<R>(budget: usize, f: impl FnOnce() -> R) -> Option<R> {
    enter(budget, |room| {
        let left = room.left();
        if left >= ENOUGH {
            return Some(f());
        }
        match grow(|_| f()) {
            Ok(r) => Some(r),
            Err(f) if left > 0 => Some(f(room)),
            Err(_) => None,
        }
    })
}

#[cfg(all(
    not(miri),
    any(target_os = "linux", target_os = "macos"),
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
mod switch {
    use corosensei::stack::DefaultStack;

    pub fn stack(size: usize) -> Option<DefaultStack> {
        DefaultStack::new(size).ok()
    }

    pub fn run_on<R>(stack: DefaultStack, f: impl FnOnce() -> R) -> R {
        corosensei::on_stack(stack, f)
    }
}

#[cfg(not(all(
    not(miri),
    any(target_os = "linux", target_os = "macos"),
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
mod switch {
    pub enum Never {}

    pub fn stack(_: usize) -> Option<Never> {
        None
    }

    pub fn run_on<R>(stack: Never, _: impl FnOnce() -> R) -> R {
        match stack {}
    }
}
