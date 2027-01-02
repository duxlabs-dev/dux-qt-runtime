//! `system` where there are no workers. The types say so.
use super::types::sandbox as own;
use super::*;
use serde_json::{Map, Value as Json};

pub(super) use super::worker::{Host, call, tell};

const REASON: &str = "Sandboxed workers need Linux.";

pub(super) fn register(_: &Engine) {}

#[derive(Default)]
pub struct Sandbox {
    context: RefCell<Map<String, Json>>,
    wanted: Cell<bool>,
    is_complete: Cell<bool>,
}
impl Native for Sandbox {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            own::CONTEXT => json::decode_sent(o, &Json::Object(self.context.borrow().clone())),
            own::REASON => REASON.into(),
            own::PID => 0.into(),
            _ => false.into(),
        }
    }
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            own::CONTEXT => {
                match json::encode_set(o, value) {
                    Json::Object(new) if *self.context.borrow() != new => {
                        self.context.replace(new);
                        o.announce(own::CONTEXT)
                    }
                    Json::Object(_) => {}
                    _ => o.warn("The context of a Sandbox has to be an object."),
                }
                None
            }
            own::RUNNING => {
                self.wanted.set(value.truthy());
                if self.is_complete.get() {
                    self.start(o)
                }
                None
            }
            _ => Some(value),
        }
    }
    fn complete(&self, o: &Obj) {
        self.is_complete.set(true);
        self.start(o)
    }
}
impl Sandbox {
    fn start(&self, o: &Obj) {
        if self.wanted.take() {
            o.warn(&format!("Could not start the sandboxed worker: {REASON}"));
            o.set(own::ERROR, REASON);
            o.announce(own::RUNNING)
        }
    }
}
pub(super) fn send(_: &Obj, _: &str, _: Value) {}

/// Nobody makes one.
#[derive(Default)]
pub struct Request {}
impl Native for Request {}
pub(super) fn reply(_: &Obj, _: Value) {}
pub(super) fn fail(_: &Obj, _: &str) {}
pub(super) fn hold(_: &Obj) {}
pub(super) fn spawn(_: &Obj, _: &Value) {}

/// Shows nothing.
#[derive(Default)]
pub struct Item {}
impl Native for Item {}
