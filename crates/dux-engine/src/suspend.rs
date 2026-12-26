//! Methods that return to JavaScript only when something has happened: a drag that ended, a dialog that was answered.

use std::cell::RefCell;
use std::rc::Rc;

use psychoscript::Waiting;
use rustc_hash::FxHashMap;

use crate::context::Ctx;
use crate::engine::{Engine, WeakEngine};
use crate::error::Error;
use crate::expr::Parked;
use crate::value::Value;

/// Code that waits for the method it called. It never goes on when this is dropped.
pub struct Suspended {
    engine: WeakEngine,
    code: Code,
}

enum Code {
    Script {
        waiting: Waiting,
        /// Whose code it is.
        caller: Option<Ctx>,
    },
    Compiled(Rc<Parked>),
}

impl Engine {
    /// For a method JavaScript is calling now: has that code wait until [`Suspended::resume`], while everything else
    /// goes on. What the method returns doesn't count then.
    ///
    /// Signal handlers, `Qt.callLater`, other callbacks, async functions and the functions of objects these call can
    /// wait. `None` when the engine or a type needs the result of the code first, as for a binding: the method has to
    /// return.
    pub fn suspend(&self) -> Option<Suspended> {
        let code = match self.js().compiled_waits() {
            Some(waits) => Code::Compiled(waits.then(|| self.js().park())?),
            None => {
                let waiting = self.js().with(|ctx| ctx.suspend())?;
                Code::Script { waiting, caller: self.js().caller() }
            }
        };
        Some(Suspended { engine: self.downgrade(), code })
    }
}

/// How far code got that may wait.
pub(crate) enum Ran {
    Ended(Value),
    Waits,
}

type Ended = Box<dyn FnOnce(&Engine, Result<Value, Error>)>;

/// Who wants to know when functions that wait have ended.
#[derive(Default)]
pub(crate) struct Ends(RefCell<FxHashMap<u64, Ended>>);

impl Engine {
    pub(crate) fn when_ended(&self, id: u64, ended: impl FnOnce(&Engine, Result<Value, Error>) + 'static) {
        self.provided_or(Ends::default).0.borrow_mut().insert(id, Box::new(ended));
    }

    fn ended(&self, id: Option<u64>, r: Result<Value, Error>) {
        let hook = id.and_then(|id| self.provided::<Ends>()?.0.borrow_mut().remove(&id));
        match (hook, r) {
            (Some(hook), r) => hook(self, r),
            (None, Err(error)) => self.warn(&error),
            (None, Ok(_)) => {}
        }
    }
}

impl Suspended {
    /// Returns from the method at the next turn of the event loop, with a value or an error to throw.
    pub fn resume(self, result: Result<Value, Error>) {
        let Some(e) = self.engine.upgrade() else { return };
        let engine = self.engine.clone();
        e.later(move || {
            if let Some(e) = engine.upgrade() {
                self.go_on(&e, result);
            }
        });
    }

    pub(crate) fn go_on(self, e: &Engine, result: Result<Value, Error>) {
        let (waiting, caller) = match self.code {
            Code::Script { waiting, caller } => (waiting, caller),
            Code::Compiled(parked) => return parked.go_on(e, result),
        };
        let run = || e.go_on(&waiting, result);
        let done = match &caller {
            Some(ctx) => e.js().with_caller(ctx, run),
            None => run(),
        };
        match done {
            None | Some((_, Ok(Ran::Waits))) => {}
            Some((id, Ok(Ran::Ended(v)))) => e.ended(id, Ok(v)),
            Some((id, Err(error))) => e.ended(id, Err(error)),
        }
    }
}
