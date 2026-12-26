//! How deep documents may call themselves. Qt 6 reaches 902 with the signal and 944 with the change handler here, and
//! updates 1153 of the bindings.

#[path = "common/input.rs"]
mod input;

use input::Input;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use dux_engine::Engine;

const URL: &str = "file:///Deep.qml";

/// What `go()` gives, and the warnings.
fn go(members: &str) -> (f64, Vec<String>) {
    let source = format!("import QtQml\nQtObject {{ id: root; property int deepest: 0\n{members}\n}}");
    let e = Engine::new(Input(Arc::new(dux_qml::compile(URL, &source).unwrap())));
    let warnings = Rc::new(RefCell::new(Vec::new()));
    let told = warnings.clone();
    e.on_warning(move |w| told.borrow_mut().push(w.message.to_string()));
    let o = e.create(URL).unwrap();
    let n = e.invoke(&o, "go", &[]).unwrap().unwrap().number();
    // The stacks in between are gone again, and there is as much room as before.
    assert_eq!(e.invoke(&o, "go", &[]).unwrap().unwrap().number(), n);
    o.destroy();
    e.shut_down();
    (n, warnings.take())
}

const SIGNAL: &str = "signal s(int i); onS: i => { deepest = i; if (i < 5000) s(i + 1) }
    function go() { deepest = 0; s(1); return deepest }";
const CHANGE: &str = "property int n: 0; onNChanged: { deepest = n; if (n > 0 && n < 5000) n = n + 1 }
    function go() { n = 0; n = 1; return deepest }";
const METHOD: &str = "function f(i) { deepest = i; if (i < 50000) root.f(i + 1) }
    function go() { try { f(1) } catch (e) { if (e.name !== 'RangeError') return -1 } return deepest }";
const CALLBACK: &str = "function f(i) { deepest = i; if (i < 50000) [i].forEach(i => root.f(i + 1)) }
    function go() { try { f(1) } catch (e) { if (e.name !== 'RangeError') return -1 } return deepest }";
const BINDINGS: &str = "property int base: 0; property var all: []
    property Component c: QtObject { property QtObject prev; property int v: prev ? prev.v + 1 : root.base }
    function go() {
        if (!all.length) for (let i = 0, p = null; i < 3000; i++) all.push(p = c.createObject(root, { prev: p }))
        base++
        return all.filter((o, i) => o.v === i + base).length
    }";

/// Where stacks can't be changed, it depends on what the thread has.
fn near_qt(n: f64) -> bool {
    let grows =
        cfg!(all(any(target_os = "linux", target_os = "macos"), any(target_arch = "aarch64", target_arch = "x86_64")));
    (if grows { 850. } else { 2. }..2000.).contains(&n)
}

#[test]
#[cfg_attr(miri, ignore = "hundreds of nested calls")]
fn what_calls_itself_through_the_engine_ends_as_deep_as_in_qt() {
    for (what, members) in [("signal", SIGNAL), ("change", CHANGE), ("bindings", BINDINGS)] {
        let (n, warnings) = go(members);
        assert!(near_qt(n), "{what}: {n}");
        // One for each time.
        assert_eq!(warnings, ["RangeError: Maximum call stack size exceeded."; 2], "{what}");
    }
}

#[test]
#[cfg_attr(miri, ignore = "thousands of nested calls")]
fn methods_go_deeper_and_can_catch_the_end() {
    for (what, members) in [("method", METHOD), ("callback", CALLBACK)] {
        let (n, warnings) = go(members);
        assert!((1000. ..50000.).contains(&n), "{what}: {n}");
        assert!(warnings.is_empty(), "{what}: {warnings:?}");
    }
}
