//! What waits until a config that was loaded anew is the one in use: windows, tray icons, dialogs.
//!
//! Without [`hold`], as in a program that never reloads, nothing waits.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Obj, WeakObj};

pub type Hook = (WeakObj, fn(&Obj));

#[derive(Default)]
struct Settling {
    held: Cell<bool>,
    hooks: RefCell<Vec<Hook>>,
}

fn of(e: &Engine) -> Rc<Settling> {
    e.provided_or(Settling::default)
}

/// Has everything wait for [`release`].
pub fn hold(e: &Engine) {
    of(e).held.set(true);
}

/// Lets go, and gives what waited, for the caller to run in the order it wants. `None` when nothing was held.
pub fn release(e: &Engine) -> Option<Vec<Hook>> {
    let s = of(e);
    s.held.replace(false).then(|| s.hooks.take())
}

pub fn ready(o: &Obj) -> bool {
    !of(o.engine()).held.get()
}

/// Runs `f` as soon as the config is in use, now if it is.
pub fn after(o: &Obj, f: fn(&Obj)) {
    let s = of(o.engine());
    if s.held.get() { s.hooks.borrow_mut().push((o.downgrade(), f)) } else { f(o) }
}
