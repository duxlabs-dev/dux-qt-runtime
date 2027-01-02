//! `worker` where no process is one.
use super::*;

/// A program that somebody else runs: there is none.
pub(crate) enum Asked {}
impl Asked {
    pub fn id(&self) -> Option<i32> {
        match *self {}
    }
    pub fn signal(&self, _: i32) {
        match *self {}
    }
    pub fn write(&self, _: &[u8]) {
        match *self {}
    }
    pub fn end_input(&self) {
        match *self {}
    }
    pub fn take(&self) -> [Vec<u8>; 2] {
        match *self {}
    }
}
#[expect(dead_code, reason = "nobody is asked for it here")]
pub(crate) struct Wanted<'a> {
    pub command: Vec<String>,
    pub dir: &'a str,
    pub clear: bool,
    pub environment: Value,
}
pub(crate) fn relays(_: &Engine, _: &[String]) -> bool {
    false
}
pub(crate) fn start(_: &Obj, _: Wanted, _: [bool; 3]) -> Option<Asked> {
    None
}
pub(crate) fn start_detached(_: &Engine, _: Wanted) {}
pub(crate) fn stopped(_: &Engine, _: i32) {}
pub(crate) fn mark(_: &Engine, _: Option<&Obj>, _: &mut std::process::Command) {}
pub(crate) fn targets_changed(_: &Engine) {}

#[derive(Default)]
pub struct Host;
impl Native for Host {
    fn read(&self, o: &Obj, _: Slot) -> Value {
        json::decode_sent(o, &serde_json::json!({}))
    }
}
pub(super) fn call(o: &Obj, _: &str, _: Value, callback: &Value) {
    let e = o.engine();
    if matches!(callback, Value::Js(_)) && e.js().is_function(callback) {
        e.run(callback, &Value::Undefined, &[Value::Undefined, "not in a sandbox".into()])
    }
}
pub(super) fn tell(_: &Obj, _: &str, _: Value) {}
