// Ported from src/core/retainable.cpp of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{SigId, WeakObj};

pub fn register(e: &Engine) {
    e.register("Quickshell", &[], &[("Retainable", &RETAINABLE), ("RetainableLock", &LOCK)]);
}

class! {
    RETAINABLE "Retainable", mod retainable {
        qt: "RetainableHook";
        kind: Kind::Abstract("Retainable can only be used as an attached object.");
        attached: HOOK;
    }
}
class! {
    HOOK "RetainableHook", mod hook {
        state: |_| Rc::new(Hook::default());
        props {
            RETAINED "retained": Ty::Bool, flag::READONLY;
        }
        signals {
            DROPPED "dropped";
            ABOUT_TO_DESTROY "aboutToDestroy";
        }
        methods {
            "lock" => |o, _| {
                let hook = o.state::<Hook>().unwrap();
                hook.asked.set(hook.asked.get() + 1);
                hook.add();
                Ok(Value::Undefined)
            };
            "unlock" => |o, _| {
                let hook = o.state::<Hook>().unwrap();
                if hook.asked.get() == 0 {
                    return Err(Error::new("Retainable object unlocked more times than it was locked!"));
                }
                hook.asked.set(hook.asked.get() - 1);
                hook.release(o);
                Ok(Value::Undefined)
            };
            "forceUnlock" => |o, _| {
                o.state::<Hook>().unwrap().finish(o);
                Ok(Value::Undefined)
            };
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Stage {
    #[default]
    Used,
    /// Its owner let go of it.
    Dropped,
    Finished,
}
#[derive(Default)]
struct Hook {
    locks: Cell<u32>,
    /// The locks code asked for with `lock()`, which are all that `unlock()` may take back.
    asked: Cell<u32>,
    stage: Cell<Stage>,
}
impl Native for Hook {}
impl Hook {
    fn add(&self) {
        self.locks.set(self.locks.get() + 1);
    }
    fn release(&self, o: &Obj) {
        self.locks.set(self.locks.get().saturating_sub(1));
        if self.locks.get() == 0 {
            self.finish(o);
        }
    }
    fn finish(&self, o: &Obj) {
        if self.stage.get() != Stage::Dropped {
            return;
        }
        self.stage.set(Stage::Finished);
        o.emit(hook::ABOUT_TO_DESTROY, &[]);
        if let Some(retained) = o.parent() {
            retained.destroy_later();
        }
    }
}

fn is_retainable(o: &Obj) -> bool {
    o.is_class(&services::notifications::NOTIFICATION) || o.is_class(&polkit::FLOW)
}

/// Destroys the object once nobody holds a lock on it.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub fn destroy(o: &Obj) {
    let Some(h) = o.attached_if(&HOOK) else { return o.destroy_later() };
    let state = h.state::<Hook>().unwrap();
    // The handlers can still lock it.
    h.emit(hook::DROPPED, &[]);
    state.stage.set(Stage::Dropped);
    if state.locks.get() == 0 {
        state.finish(&h);
    } else {
        h.set(hook::RETAINED, true);
    }
}

class! {
    LOCK "RetainableLock", mod lock {
        qt: "RetainableLock";
        state: |_| Rc::new(Lock::default());
        props {
            OBJECT "object": Ty::Object("");
            LOCKED "locked": Ty::Bool;
            RETAINED "retained": Ty::Bool, flag::READONLY | flag::COMPUTED;
        }
        signals {
            DROPPED "dropped";
            ABOUT_TO_DESTROY "aboutToDestroy";
        }
    }
}
#[derive(Default)]
struct Lock {
    hook: RefCell<Option<(WeakObj, [u64; 3])>>,
    holds: Cell<bool>,
}
impl Lock {
    fn hook(&self) -> Option<Obj> {
        self.hook.borrow().as_ref()?.0.upgrade()
    }
    fn is_retained(&self) -> bool {
        self.hook().is_some_and(|h| h.flag(hook::RETAINED))
    }
    /// Takes the lock or gives it back, as `locked` says. The original always takes one with the object, and never
    /// gives that one back.
    fn hold(&self, on: bool) {
        if let Some(h) = self.hook()
            && self.holds.replace(on) != on
        {
            let state = h.state::<Hook>().unwrap();
            if on { state.add() } else { state.release(&h) }
        }
    }
    fn leave(&self) {
        self.hold(false);
        self.holds.set(false);
        if let Some((h, ids)) = self.hook.take()
            && let Some(h) = h.upgrade()
        {
            for id in ids {
                h.disconnect(id);
            }
        }
    }
    fn follow(&self, o: &Obj, target: &Obj) {
        let h = target.attached(&HOOK);
        let retell = |from, to| {
            let lock = o.downgrade();
            h.on(from, move |_, _| {
                if let Some(o) = lock.upgrade() {
                    o.emit(to, &[])
                }
            })
        };
        let lock = o.downgrade();
        let retained = h.on(SigId::changed(hook::RETAINED), move |_, _| {
            if let Some(o) = lock.upgrade() {
                o.emit(SigId::changed(lock::RETAINED), &[])
            }
        });
        let ids =
            [retell(hook::DROPPED, lock::DROPPED), retell(hook::ABOUT_TO_DESTROY, lock::ABOUT_TO_DESTROY), retained];
        self.hook.replace(Some((h.downgrade(), ids)));
    }
}
impl Native for Lock {
    fn read(&self, _: &Obj, _: Slot) -> Value {
        self.is_retained().into()
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == lock::OBJECT {
            let before = self.is_retained();
            self.leave();
            let target = o.obj(slot);
            if let Some(target) = &target {
                if is_retainable(target) {
                    self.follow(o, target);
                } else {
                    o.engine().warn(&Error::new("RetainableLock.object is not a Retainable object"));
                }
            }
            self.hold(o.flag(lock::LOCKED));
            if self.is_retained() != before {
                o.emit(SigId::changed(lock::RETAINED), &[])
            }
        } else if slot == lock::LOCKED {
            self.hold(o.flag(slot));
        }
    }
    fn leaving(&self, _: &Obj) {
        self.leave();
    }
}
