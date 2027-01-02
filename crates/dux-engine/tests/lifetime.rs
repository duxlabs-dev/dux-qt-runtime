use dux_engine::{
    Engine, Error, Native, Obj, Source, Tidy, Value,
    binding::{Binding, Source as Computation},
    builtin::QT_OBJECT,
    class,
};
use dux_qml::unit::Unit;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

/// One document, whatever the url.
struct Text(&'static str);
impl Source for Text {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, self.0).unwrap()))
    }
}

const INPUT: Text = Text("import QtQml\nQtObject { property int x: 1; property int y: x+1; property var z: [x] }");

class! { NAMED "Named": QT_OBJECT, mod named { props { NAME "name": Ty::String; } } }

#[test]
fn settling_a_waiting_binding_can_destroy_its_owner() {
    let e = Engine::new(INPUT);
    let o = Obj::new(&e, e.native_type(&NAMED), None);
    let owner = o.downgrade();
    let b = Binding::new(
        &o,
        named::NAME,
        None,
        Computation::Native(Box::new(move || {
            owner.upgrade().unwrap().destroy();
            Value::from("gone")
        })),
    );
    o.bind(named::NAME, None, b);
    assert!(matches!(o.get(named::NAME), Value::Undefined));
    o.write(named::NAME, Value::from("ignored")).unwrap();
    o.set_quiet(named::NAME, "ignored");
    e.shut_down();
}

#[derive(Default)]
struct State(Cell<usize>);
impl Native for State {
    fn leaving(&self, o: &Obj) {
        if self.0.replace(self.0.get() + 1) == 0 {
            o.destroy();
        }
    }
}
class! { TEST "Test": QT_OBJECT, mod test {state: |_| Rc::new(State::default());} }

#[test]
fn reentering_destroy_runs_leaving_once() {
    let e = Engine::new(INPUT);
    let o = Obj::of(&e, &TEST);
    o.destroy();
    assert_eq!(o.state::<State>().unwrap().0.get(), 1);
    e.shut_down();
}

#[test]
fn shutdown_cancels_pending_creation() {
    use dux_engine::incubate::{Mode, Status};
    let e = Engine::new(INPUT);
    let pending = e.incubate(Mode::Later, || panic!("cancelled"), |_| panic!("cancelled"));
    e.shut_down();
    assert_eq!(pending.status(), Status::Null);
}
#[test]
fn shutdown_releases_the_engine() {
    let e = Engine::new(INPUT);
    let weak = e.downgrade();
    e.shut_down();
    drop(e);
    assert!(weak.upgrade().is_none());
}
#[test]
fn shutdown_releases_compiled_documents() {
    let e = Engine::new(INPUT);
    let url = "file:///Test.qml";
    let root = e.create(url).unwrap();
    let doc = e.doc(url).unwrap().weak();
    root.destroy();
    drop(root);
    e.shut_down();
    drop(e);
    assert!(doc.upgrade().is_none());
}

#[test]
fn callbacks_can_replace_themselves() {
    let e = Engine::new(INPUT);
    let weak = e.downgrade();
    e.on_wake(move || weak.upgrade().unwrap().on_wake(|| {}));
    e.later(|| {});
    let weak = e.downgrade();
    e.on_warning(move |_| weak.upgrade().unwrap().on_warning(|_| {}));
    e.warn(&Error::new("warning"));
    let weak = e.downgrade();
    e.on_log(move |_, _| weak.upgrade().unwrap().on_log(|_, _| {}));
    e.log(dux_engine::builtin::Level::Info, "log");
    e.shut_down();
}

#[test]
fn disconnect_predicate_can_disconnect_another_handler() {
    let e = Engine::new(INPUT);
    let o = Obj::of(&e, &QT_OBJECT);
    let signal = dux_engine::SigId::changed(0);
    let first = o.on(signal, |_, _| {});
    let next = o.on(signal, |_, _| {});
    o.disconnect_where(|_, id, _| {
        if id == first {
            o.disconnect(next);
        }
        id == first
    });
    assert!(!o.is_listened(signal));
    o.destroy();
    e.shut_down();
}

#[test]
fn ownership_cannot_cycle() {
    let e = Engine::new(INPUT);
    let parent = Obj::of(&e, &QT_OBJECT);
    let child = Obj::of(&e, &QT_OBJECT);
    child.set_parent(Some(&parent));
    parent.set_parent(Some(&child));
    assert!(parent.parent().is_none());
    parent.destroy();
    e.shut_down();
}

#[derive(Default)]
struct Recursive(Cell<u32>);
impl Native for Recursive {
    fn changed(&self, o: &Obj, slot: usize, _: &Value) {
        let n = self.0.get() + 1;
        self.0.set(n);
        // Stop even if the engine fails to guard this path.
        if n < 2000 {
            o.set(slot, n as f64);
        }
    }
}
class! { RECURSIVE "Recursive": QT_OBJECT, mod recursive {
 state: |_| Rc::new(Recursive::default());
 props { NUMBER "number": Ty::Int; }
} }

#[test]
fn native_changes_and_signals_have_a_recursion_limit() {
    let e = Engine::new(INPUT);
    let o = Obj::of(&e, &RECURSIVE);
    let warnings = Rc::new(Cell::new(0));
    let seen = warnings.clone();
    e.on_warning(move |w| {
        assert!(w.message.contains("Maximum call stack"));
        seen.set(seen.get() + 1);
    });
    o.set(recursive::NUMBER, -1.);
    let calls = Rc::new(Cell::new(0));
    let seen = calls.clone();
    let signal = dux_engine::SigId::changed(0);
    o.on(signal, move |o, _| {
        seen.set(seen.get() + 1);
        if seen.get() < 2000 {
            o.emit(signal, &[]);
        }
    });
    o.emit(signal, &[]);
    assert_eq!(warnings.get(), 2);
    assert!(calls.get() < 2000);
    assert!(o.state::<Recursive>().unwrap().0.get() < 2000);
    o.destroy();
    e.shut_down();
}

const CHURN: &str = "import QtQml
QtObject {
    // An id reached through a list has no scalar property pinning its wrapper.
    property list<QtObject> children: [QtObject {
        id: other
        property int v: 1
        function f() { return 1 }
    }]
    // Enough that a collection takes many steps, which run between calls.
    property var kept: {
        const all = []
        for (let i = 0; i < 50000; i++)
            all.push({ i })
        return all
    }
    property int turn: 0
    property int sum: {
        const garbage = []
        for (let i = 0; i < 300; i++)
            garbage.push([turn, { i }])
        // Seldom, so that the marking falls between two reads and the sweep doesn't.
        if (turn % 37)
            return 2
        try { return other.v + other.f() } catch (e) { return -1 }
    }
}";

#[test]
fn objects_and_methods_outlive_their_collected_wrappers() {
    let e = Engine::new(Text(CHURN));
    let o = e.create("churn").unwrap();
    let [turn, sum] = ["turn", "sum"].map(|n| o.ty().slot(dux_engine::Atom::new(n)).unwrap());
    for i in 0..if cfg!(miri) { 20 } else { 3000 } {
        o.set(turn, i);
        assert_eq!(o.num(sum), 2.0, "in turn {i}");
    }
    e.shut_down();
}

#[test]
fn a_binding_stopped_by_its_expression_cannot_subscribe_again() {
    let e = Engine::new(INPUT);
    let owner = Obj::of(&e, &QT_OBJECT);
    let source = Obj::of(&e, &QT_OBJECT);
    let other = source.clone();
    let weak = owner.downgrade();
    let b = Binding::new(
        &owner,
        0,
        None,
        Computation::Native(Box::new(move || {
            weak.upgrade().unwrap().destroy();
            other.read(0)
        })),
    );
    owner.bind(0, None, b.clone());
    b.run_first();
    assert_eq!(Rc::weak_count(&b), 0);
    source.destroy();
    e.shut_down();
}

#[test]
fn shutdown_releases_installed_callbacks() {
    let e = Engine::new(INPUT);
    let weak = e.downgrade();
    let captured = e.clone();
    e.on_wake(move || {
        let _ = captured.next_due();
    });
    e.shut_down();
    drop(e);
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_collected_wrapper_cannot_destroy_a_rewrapped_or_adopted_object() {
    let e = Engine::new(INPUT);
    let make = || {
        let o = Obj::of(&e, &QT_OBJECT);
        o.set_script_owned(true);
        drop(e.js().object(&[("child", Value::Object(o.clone()))]));
        o
    };
    let parent = Obj::of(&e, &QT_OBJECT);
    let adopted = make();
    let rewrapped = make();
    let orphan = make();
    e.js().collect_garbage();
    adopted.set_parent(Some(&parent));
    let kept = e.js().object(&[("child", Value::Object(rewrapped.clone()))]);
    e.poll();
    assert!(orphan.is_destroyed());
    assert!(!rewrapped.is_destroyed());
    assert!(!adopted.is_destroyed());
    drop(kept);
    e.js().collect_garbage();
    e.poll();
    assert!(rewrapped.is_destroyed());
    parent.destroy();
    assert!(adopted.is_destroyed());
    e.shut_down();
}

#[derive(Default)]
struct Left(Rc<Cell<bool>>);
impl Native for Left {
    fn leaving(&self, _: &Obj) {
        self.0.set(true);
    }
}
class! { ORPHAN "Orphan": QT_OBJECT, mod orphan {state: |_| Rc::new(Left::default());} }

#[test]
fn finalizing_the_only_owner_runs_destruction_hooks() {
    let e = Engine::new(INPUT);
    let o = Obj::of(&e, &ORPHAN);
    let left = o.state::<Left>().unwrap().0.clone();
    o.set_script_owned(true);
    drop(e.js().object(&[("child", Value::Object(o))]));
    e.js().collect_garbage();
    e.poll();
    assert!(left.get());
    e.shut_down();
}

#[test]
fn weak_tables_and_finalizers_follow_wrappers_through_handle_reuse() {
    let e = Engine::new(INPUT);
    let js = e.js();
    let target = Obj::of(&e, &QT_OBJECT);
    let check = js.with(|ctx| {
        let f = ctx
            .eval_module(
                r#"
            let calls = 0, weak;
            const map = new WeakMap(), set = new WeakSet();
            const reg = new FinalizationRegistry(n => calls += n);
            return function (o) {
                if (!weak) {
                    weak = new WeakRef(o);
                    map.set(o, {back: o});
                    set.add(o);
                    reg.register(o, 10, o);
                    reg.unregister(o);
                    reg.register(o, 1);
                }
                return [weak.deref() === o, weak.deref() === undefined,
                        map.get(o)?.back === o, set.has(o), calls].join();
            }
        "#,
                "weak.js",
            )
            .unwrap();
        js.from_js(ctx, f)
    });
    let probe = |o: &Obj| e.call(&check, &Value::Undefined, &[Value::Object(o.clone())]).unwrap().text();
    let collect = || {
        for _ in 0..3 {
            js.collect_garbage();
            e.poll();
        }
    };
    let keep = js.object(&[("o", Value::Object(target.clone()))]);
    assert_eq!(&*probe(&target), "true,false,true,true,0");
    collect();
    assert_eq!(&*probe(&target), "true,false,true,true,0");
    drop(keep);
    collect();
    let other = Obj::of(&e, &QT_OBJECT);
    assert_eq!(&*probe(&other), "false,true,false,false,1");
    assert_eq!(&*probe(&target), "false,true,false,false,1");
    collect();
    assert_eq!(&*probe(&target), "false,true,false,false,1");
    target.destroy();
    other.destroy();
    e.shut_down();
}

/// The collector gives the place of an error that is gone to a later one, which was thrown elsewhere.
#[test]
fn an_error_names_its_own_line_after_others_were_collected() {
    let e = Engine::new(Text(
        r#"import QtQml
        QtObject {
            property int number
            property var kept: []
            function first(n) {
                return (() => {
                    while (n--) kept.push({})
                    try { number = {} } catch (e) { return e.stack }
                })()
            }
            function second() {
                return (() => { try { number = {} } catch (e) { return e.stack } })()
            }
        }"#,
    ));
    let o = e.create("file:///Errors.qml").unwrap();
    let call = |name: &str, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap().text();
    for n in 0..64 {
        let stack = call("first", &[n.into()]);
        assert!(stack.starts_with("@file:///Errors.qml:8\n"), "{n}: {stack}");
        e.js().collect_garbage();
        let stack = call("second", &[]);
        assert!(stack.starts_with("@file:///Errors.qml:12\n"), "{n}: {stack}");
        e.js().collect_garbage();
    }
    o.destroy();
    e.shut_down();
}

#[test]
fn qml_properties_keep_dynamic_objects_and_their_weak_map_entries() {
    let e = Engine::new(INPUT);
    e.register_embedded(
        "Local",
        "Holder",
        "file:///Holder.qml",
        r#"
import QtQml
QtObject {
 property Component maker: Component { QtObject { property int value: 42 } }
 property var kept
 property QtObject typed
 property QtObject child: QtObject {}
 property var map
 function init() {
   kept = maker.createObject(null)
   typed = maker.createObject(null)
   map = new WeakMap()
   map.set(child, 1)
   map.set(kept, 2)
 }
 function read() { return [kept?.value, typed?.value, map.get(child), map.get(kept)].join() }
}
    "#,
    );
    let o = e.create("file:///Holder.qml").unwrap();
    let call = |name| e.invoke(&o, name, &[]).unwrap().unwrap().text();
    call("init");
    assert_eq!(&*call("read"), "42,42,1,2");
    for _ in 0..5 {
        e.js().collect_garbage();
        e.poll();
    }
    assert_eq!(&*call("read"), "42,42,1,2");
    for name in ["kept", "typed"] {
        let slot = o.ty().slot(dux_engine::Atom::new(name)).unwrap();
        let target = o.obj(slot).unwrap();
        o.set(slot, Value::Null);
        e.js().collect_garbage();
        e.poll();
        assert!(target.is_destroyed(), "{name} was still pinned");
    }
    o.destroy();
    e.shut_down();
}

/// What a program put on an object stays when the object gets an owner or loses it, and goes with it.
#[test]
fn own_properties_follow_the_owner_of_their_object() {
    let e = Engine::new(Text(
        "import QtQml
        QtObject {
            id: root
            property QtObject child: QtObject { function f() { } }
            function mark(back) {
                Object.defineProperty(root, 'own', { value: 'top' });
                Object.defineProperty(child, 'own', { value: back });
                child.f.own = back;
            }
            function read() { return [root.own, child.own === root, child.f.own === root].join() }
        }",
    ));
    let made = || {
        let o = e.create("file:///Own.qml").unwrap();
        o.set_script_owned(true);
        let keeper = e.js().object(&[("o", Value::Object(o.clone()))]);
        e.invoke(&o, "mark", &[Value::Object(o.clone())]).unwrap().unwrap();
        (o, keeper)
    };
    let collect = || {
        for _ in 0..3 {
            e.js().collect_garbage();
            e.poll();
        }
    };
    let read = |o: &Obj| e.invoke(o, "read", &[]).unwrap().unwrap().text();

    let (o, keeper) = made();
    collect();
    assert_eq!(&*read(&o), "top,true,true");
    drop(keeper);
    collect();
    assert!(o.is_destroyed());

    let parent = Obj::of(&e, &QT_OBJECT);
    let (o, keeper) = made();
    o.set_parent(Some(&parent));
    drop(keeper);
    collect();
    assert_eq!(&*read(&o), "top,true,true");
    o.set_parent(None);
    o.set_script_owned(true);
    collect();
    assert!(o.is_destroyed());

    let (o, keeper) = made();
    o.set_parent(Some(&parent));
    drop(keeper);
    parent.destroy();
    assert!(o.is_destroyed());
    e.shut_down();
}

/// An event has no owner that could end it, and a screen only until it is unplugged.
#[test]
fn what_a_program_puts_on_an_event_goes_with_it() {
    let e = Engine::new(Text(
        "import QtQml
        QtObject {
            id: root
            property Component part: QtObject { property var back }
            property var seen: new WeakSet()
            function mark(o) {
                Object.defineProperty(o, 'own', { value: o });
                seen.add(o);
                o.saved = part.createObject(null);
                o.saved.back = o;
            }
            function read(o) { return o.own === o && seen.has(o) }
        }",
    ));
    let root = e.create("file:///Own.qml").unwrap();
    let collect = || {
        for _ in 0..3 {
            e.js().collect_garbage();
            e.poll();
        }
    };
    let made = |lasting: bool| {
        let o = Obj::of(&e, &QT_OBJECT);
        o.set_lasting(lasting);
        e.invoke(&root, "mark", &[Value::Object(o.clone())]).unwrap().unwrap();
        o
    };
    let event = made(false).downgrade();
    collect();
    assert!(event.upgrade().is_none());

    let screen = made(true);
    collect();
    assert_eq!(&*e.invoke(&root, "read", &[Value::Object(screen.clone())]).unwrap().unwrap().text(), "true");
    screen.set_lasting(false);
    let weak = screen.downgrade();
    drop(screen);
    collect();
    assert!(weak.upgrade().is_none());
    root.destroy();
    e.shut_down();
}

/// Only the program has a component it asked for, though that knows the document.
#[test]
fn what_a_program_puts_on_a_component_goes_with_it() {
    let e = Engine::new(Text(
        "import QtQml
        QtObject {
            property var seen: new WeakSet()
            property var refs: []
            property Component own: QtObject { }
            function make() {
                for (const put of [c => seen.add(c), c => Object.defineProperty(c, 'own', { value: c }), c => seen.add(c.createObject)]) {
                    const c = Qt.createComponent('Nothing.qml');
                    put(c);
                    refs.push(new WeakRef(c));
                }
                seen.add(own);
            }
            function left() { return [refs.filter(r => r.deref()).length, seen.has(own)].join() }
        }",
    ));
    let root = e.create("file:///Own.qml").unwrap();
    e.invoke(&root, "make", &[]).unwrap().unwrap();
    for _ in 0..3 {
        e.js().collect_garbage();
        e.poll();
    }
    assert_eq!(&*e.invoke(&root, "left", &[]).unwrap().unwrap().text(), "0,true");
    root.destroy();
    e.shut_down();
}

/// The content of a window a script made may lead back to it.
#[test]
fn what_an_object_keeps_can_lead_back_to_it() {
    let e = Engine::new(Text(
        "import QtQml
        QtObject {
            property var info: new WeakMap()
            function mark(kept, whole) {
                Object.defineProperty(kept, 'whole', { value: whole });
                info.set(kept, { whole });
                kept.named = whole;
            }
        }",
    ));
    let root = e.create("file:///Own.qml").unwrap();
    for owned_first in [true, false] {
        let (whole, kept) = (Obj::of(&e, &QT_OBJECT), Obj::of(&e, &QT_OBJECT));
        whole.own(kept.clone());
        whole.set_script_owned(owned_first);
        let keeper = e.js().object(&[("o", Value::Object(whole.clone()))]);
        e.invoke(&root, "mark", &[Value::Object(kept.clone()), Value::Object(whole.clone())]).unwrap().unwrap();
        whole.set_script_owned(true);
        e.js().collect_garbage();
        e.poll();
        assert!(!whole.is_destroyed());
        drop(keeper);
        for _ in 0..3 {
            e.js().collect_garbage();
            e.poll();
        }
        assert!(whole.is_destroyed() && kept.is_destroyed(), "{owned_first}");
    }
    root.destroy();
    e.shut_down();
}

#[test]
fn script_owned_property_cycles_follow_js_reachability() {
    let e = Engine::new(INPUT);
    let a = e.create("file:///A.qml").unwrap();
    let b = e.create("file:///B.qml").unwrap();
    let slot = a.ty().slot(dux_engine::Atom::new("z")).unwrap();
    let keeper = e.js().object(&[("a", Value::Object(a.clone()))]);
    for o in [&a, &b] {
        o.set_script_owned(true);
        o.unbind(slot, None);
    }
    a.set(slot, Value::Object(b.clone()));
    b.set(slot, Value::Object(a.clone()));
    let collect = || {
        for _ in 0..3 {
            e.js().collect_garbage();
            e.poll();
        }
    };
    collect();
    assert!(!a.is_destroyed() && !b.is_destroyed());
    drop(keeper);
    collect();
    assert!(a.is_destroyed() && b.is_destroyed());
    e.shut_down();
}

#[test]
fn saved_wrapper_handles_survive_collection_and_slot_reuse() {
    let e = Engine::new(INPUT);
    e.on_warning(|e| panic!("{e:?}"));
    let url = "file:///Wrappers.qml";
    e.register_embedded(
        "Local",
        "Wrappers",
        url,
        r#"
import QtQml
QtObject {
    property list<QtObject> items: [QtObject {
        id: child
        property int n: 5
        function read() { return n }
    }]
    property list<int> numbers: [3, 4]
    property point p: Qt.point(7, 8)
    property int source: 1
    property int bound
    function save() {
        return [child, child.read, items, numbers, p, Component, Qt.binding(() => source + 1)]
    }
    function check(a) {
        bound = a[6]
        source++
        return a[0] === child && a[1] === child.read && a[1].call(child) === 5 &&
            a[2][0] === child && a[3][0] === 3 && a[4].x === 7 &&
            a[5].Ready === 1 && bound === source + 1
    }
}
"#,
    );
    let o = e.create(url).unwrap();
    let invoke = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap();
    let kept = [invoke("save", &[])];
    let (rounds, saves) = if cfg!(miri) { (2, 5) } else { (20, 100) };
    for _ in 0..rounds {
        for _ in 0..saves {
            drop(invoke("save", &[]));
        }
        e.js().collect_garbage();
        assert!(matches!(invoke("check", &kept), Value::Bool(true)));
    }
    drop(kept);
    o.destroy();
    e.shut_down();
}

#[test]
fn rewrapping_a_chain_before_queued_deletion_reaches_the_tail() {
    let e = Engine::new(INPUT);
    let nodes: Vec<_> = (0..1000).map(|_| e.create("file:///Link.qml").unwrap()).collect();
    let slot = nodes[0].ty().slot(dux_engine::Atom::new("z")).unwrap();
    for node in &nodes {
        node.set_script_owned(true);
        node.unbind(slot, None);
    }
    for pair in nodes.windows(2) {
        pair[0].set(slot, Value::Object(pair[1].clone()));
    }
    e.js().collect_garbage();
    let keeper = e.js().object(&[("head", Value::Object(nodes[0].clone()))]);
    e.poll();
    assert!(nodes.iter().all(|o| !o.is_destroyed()));
    drop(keeper);
    e.js().collect_garbage();
    e.poll();
    assert!(nodes.iter().all(Obj::is_destroyed));
    e.shut_down();
}

#[test]
fn explicit_script_alias_shadows_an_imported_type() {
    struct Aliased;
    impl Source for Aliased {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            let code = if url.ends_with(".js") {
                "function answer() { return 42 }"
            } else {
                "import QtQml\nimport \"tools.js\" as Timer\nQtObject { property int result: Timer.answer() }"
            };
            Ok(Arc::new(dux_qml::compile(url, code).unwrap()))
        }
    }
    let engine = Engine::new(Aliased);
    engine.on_warning(|w| panic!("{w}"));
    let root = engine.create("file:///main.qml").unwrap();
    assert_eq!(root.get_named("result").unwrap().number(), 42.);
    root.destroy();
    engine.shut_down();
}

#[test]
fn readonly_object_lists_can_replace_their_contents() {
    let e = Engine::new(INPUT);
    e.on_warning(|w| panic!("{w}"));
    let owner = Obj::of(&e, &QT_OBJECT);
    let code = r#"import QtQml
        QtObject {
            readonly property list<QtObject> entries: []
            property int before: 0
            Component.onCompleted: {
                entries.push(this)
                before = entries.length
                entries = entries.filter(w => false)
            }
        }"#;
    let o = e.create_unit(dux_qml::compile("file:///List.qml", code).unwrap(), code, &owner).unwrap();
    assert_eq!(o.get_named("before").unwrap().number(), 1.);
    assert!(matches!(o.get_named("entries"),Some(Value::List(list)) if list.is_empty()));
    owner.destroy();
    e.shut_down();
}

#[test]
fn callbacks_see_a_destroyed_component_id_as_null() {
    let e = Engine::new(INPUT);
    e.on_warning(|w| panic!("{w}"));
    let owner = Obj::of(&e, &QT_OBJECT);
    let code = "import QtQml\nQtObject { id: root; property var callback: () => root }";
    let o = e.create_unit(dux_qml::compile("file:///Late.qml", code).unwrap(), code, &owner).unwrap();
    let callback = o.get_named("callback").unwrap();
    assert_eq!(e.call(&callback, &Value::Undefined, &[]).unwrap().as_object(), Some(o.clone()));
    o.destroy();
    assert!(matches!(e.call(&callback, &Value::Undefined, &[]).unwrap(), Value::Null));
    owner.destroy();
    e.shut_down();
}

/// As Qt 6.12 does.
#[test]
fn delayed_calls_of_a_destroyed_object_end_unless_they_hold_more_than_it() {
    let e = Engine::new(INPUT);
    let said = Rc::new(RefCell::new(Vec::new()));
    let warnings = said.clone();
    e.on_warning(move |w| warnings.borrow_mut().push(w.message.clone()));
    let owner = Obj::of(&e, &QT_OBJECT);
    let code = r#"import QtQml
    QtObject {
        id: root
        property bool go
        property var bound: () => ended("bound")
        function ended(s) {}
        function none() { Qt.callLater(() => none.ended) }
        function local() { const x = 1; Qt.callLater(() => local.x) }
        function nested() { (() => Qt.callLater(() => nested.ended))() }
        function param(p) { Qt.callLater(() => param[p]) }
        function around() { Qt.callLater(() => { this; around.ended }) }
        function caught() { try { throw 1 } catch (e) { Qt.callLater(() => caught.ended) } }
        function all() { none(); local(); nested(); param(1); around(); caught(); Qt.callLater(bound); go = true }
        onGoChanged: Qt.callLater(() => handler.ended)
    }"#;
    let o = e.create_unit(dux_qml::compile("file:///Delayed.qml", code).unwrap(), code, &owner).unwrap();
    e.invoke(&o, "all", &[]).unwrap().unwrap();
    o.destroy();
    e.poll();
    e.poll();
    let gone = |name: &str| {
        format!("ReferenceError: {name} is not defined (exception occurred during delayed function evaluation)")
    };
    assert_eq!(*said.borrow(), ["param", "around", "caught", "handler"].map(gone));
    owner.destroy();
    e.shut_down();
}

#[test]
fn deferred_work_remains_separate_across_turns() {
    let e = Engine::new(INPUT);
    let weak = e.downgrade();
    e.later(move || weak.upgrade().unwrap().later(|| {}));
    assert!(e.has_deferred());
    e.poll();
    assert!(e.has_deferred());
    e.poll();
    assert!(!e.has_deferred());
    e.shut_down();
}

class! { GROUPS "Groups": QT_OBJECT, mod groups {
    props {
        A "a": dux_engine::Ty::Group(&QT_OBJECT);
        B "b": dux_engine::Ty::Group(&QT_OBJECT);
    }
} }
class! { DERIVED_GROUPS "DerivedGroups": GROUPS, mod derived_groups {
    props { LAST "last": dux_engine::Ty::Int; }
} }

#[test]
fn sparse_slots_retire_inherited_groups_in_any_access_order() {
    let e = Engine::new(INPUT);
    let o = Obj::of(&e, &DERIVED_GROUPS);
    o.set_quiet(derived_groups::LAST, 42);
    let b = o.group(groups::B).unwrap();
    assert!(!o.has_group(groups::A));
    let a = o.group(groups::A).unwrap();
    assert_eq!(o.num(derived_groups::LAST), 42.);
    o.destroy();
    assert!(a.is_destroyed() && b.is_destroyed());
    e.shut_down();
}

const HELD: &str = "import QtQml
QtObject {
    property QtObject one: QtObject { property int a: 5 }
    property var held
    function hold() { const o = one; held = () => `${o.a} ${typeof o} ${[o].filter(x => x.a !== 5).length}` }
    function look() { return held() }
}";

#[test]
fn a_destroyed_object_that_code_holds_reads_as_empty() {
    let e = Engine::new(Text(HELD));
    let o = e.create("file:///Held.qml").unwrap();
    let look = || e.invoke(&o, "look", &[]).unwrap().unwrap().text().to_string();
    _ = e.invoke(&o, "hold", &[]).unwrap();
    assert_eq!(look(), "5 object 0");
    o.get_named("one").unwrap().as_object().unwrap().destroy();
    assert_eq!(look(), "undefined object 1");
    o.destroy();
    e.shut_down();
}

/// `X` and `Y` use `Worse`, whose mistake is only told for the first of them.
#[test]
fn what_uses_a_mistake_is_not_told_to_be_free_of_them() {
    struct Mistaken(Rc<RefCell<Vec<String>>>);
    impl Source for Mistaken {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            let text = match url.rsplit('/').next() {
                Some("Worse.qml") => {
                    "import QtQml\nQtObject { property Component c: Component { QtObject { nope: 1 } } }"
                }
                Some("Good.qml") => "import QtQml\nQtObject {}",
                _ => "import QtQml\nQtObject { property Component c: Component { Worse {} } }",
            };
            Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
        }
        fn list(&self, _: &str) -> Option<Vec<String>> {
            Some(["Good.qml", "Worse.qml", "X.qml", "Y.qml"].map(String::from).into())
        }
        fn checked(&self, urls: &[dux_engine::Atom]) {
            self.0.borrow_mut().extend(urls.iter().map(|url| url.str().to_string()));
        }
    }
    let told = Rc::<RefCell<Vec<String>>>::default();
    let engine = Engine::new(Mistaken(told.clone()));
    assert!(engine.load("file:///Good.qml").is_ok());
    assert!(engine.load("file:///X.qml").is_err());
    _ = engine.load("file:///Y.qml");
    assert_eq!(*told.borrow(), ["file:///Good.qml"]);
    engine.shut_down();
}

#[test]
fn reopening_a_component_keeps_its_unit_after_releasing_the_plan() {
    struct Files(Rc<Cell<usize>>);
    impl Source for Files {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            let text = if url.ends_with("/Popup.qml") {
                self.0.set(self.0.get() + 1);
                "import QtQml\nQtObject { property int count: 0 }"
            } else {
                assert!(url.ends_with("/Root.qml"));
                r#"import QtQml
                QtObject {
                    function open() {
                        const component = Qt.createComponent("Popup.qml", Component.PreferSynchronous)
                        const popup = component.createObject(this)
                        const value = ++popup.count
                        popup.destroy()
                        component.destroy()
                        return value
                    }
                }"#
            };
            Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
        }
        fn list(&self, _: &str) -> Option<Vec<String>> {
            Some(vec!["Root.qml".into(), "Popup.qml".into()])
        }
    }

    let count = Rc::new(Cell::new(0));
    let e = Engine::new(Files(count.clone()));
    e.on_warning(|err| panic!("{err}"));
    let root = e.create("file:///app/Root.qml").unwrap();
    for _ in 0..10 {
        assert_eq!(e.invoke(&root, "open", &[]).unwrap().unwrap().number(), 1.);
        e.poll();
        e.release_unused();
        assert_eq!(count.get(), 1);
    }
    root.destroy();
    e.shut_down();
}

#[test]
fn tidying_in_steps_leaves_everything_as_it_was() {
    let e = Engine::new(Text(
        r#"import QtQml
                QtObject {
                    id: root
                    property int count: 2
                    property int twice: count * 2
                    property var kept: () => count + twice
                    property list<QtObject> parts: [QtObject { property int more: root.twice + 1 }, QtObject {}]
                    function put(n) { count = n }
                    function ask() { return kept() }
                    function sum(a) { return [1, 2].map(x => x * a + count).join() }
                }"#,
    ));
    e.on_warning(|err| panic!("{err}"));
    let root = e.create("file:///app/Root.qml").unwrap();
    let sum = |a: f64| e.invoke(&root, "sum", &[a.into()]).unwrap().unwrap().to_string();
    let kept = || e.invoke(&root, "ask", &[]).unwrap().unwrap().number();
    let put = |n: u32| assert!(e.invoke(&root, "put", &[f64::from(n).into()]).is_some());
    assert_eq!((sum(3.), kept()), ("5,8".into(), 6.));
    for all in [true, false, false] {
        e.forget_calls(all);
        e.js().collect_garbage();
        let mut tidy = Tidy::new(&e, Some(&root), true);
        let mut steps = 1;
        while tidy.go_on(&e, || false) {
            // Whatever runs in between finds all it needs.
            put(steps);
            assert_eq!(kept(), f64::from(steps * 3));
            steps += 1;
        }
        assert!(steps > 2);
        put(2);
        assert_eq!((sum(3.), kept()), ("5,8".into(), 6.));
    }
    root.destroy();
    e.shut_down();
}

#[test]
fn failed_dynamic_component_can_be_destroyed_by_its_caller() {
    struct Files;
    impl Source for Files {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            let text = if url.ends_with("/Broken.qml") {
                "import QtQml\nUnavailable {}"
            } else {
                r#"import QtQml
                QtObject {
                    function probe() {
                        const c = Qt.createComponent("Broken.qml", Component.PreferSynchronous)
                        const failed = c.status === Component.Error && c.errorString().length > 0
                        c.destroy()
                        return failed ? 1 : 0
                    }
                }"#
            };
            Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
        }
        fn list(&self, _: &str) -> Option<Vec<String>> {
            Some(vec!["Root.qml".into(), "Broken.qml".into()])
        }
    }
    let e = Engine::new(Files);
    let root = e.create("file:///app/Root.qml").unwrap();
    assert_eq!(e.invoke(&root, "probe", &[]).unwrap().unwrap().number(), 1.);
    e.poll();
    root.destroy();
    e.shut_down();
}

#[test]
fn a_view_that_is_gone_leaves_its_chooser() {
    let e = Engine::new(INPUT);
    e.on_warning(|w| panic!("{w}"));
    let owner = Obj::of(&e, &QT_OBJECT);
    let code = r#"import QtQml
    import QtQml.Models
    QtObject {
        id: root
        property DelegateChooser chooser: DelegateChooser { DelegateChoice { QtObject {} } }
        property Instantiator view: Instantiator { model: 2; delegate: root.chooser }
    }"#;
    let o = e.create_unit(dux_qml::compile("file:///Views.qml", code).unwrap(), code, &owner).unwrap();
    let part = |name| o.get_named(name).unwrap().as_object().unwrap();
    let (chooser, view) = (part("chooser"), part("view"));
    assert!(chooser.is_listened(dux_engine::models::chooser::CHANGED));
    view.destroy();
    assert!(!chooser.is_listened(dux_engine::models::chooser::CHANGED));
    owner.destroy();
    e.shut_down();
}

struct StandsIn;
impl Source for StandsIn {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        let text = match url {
            "file:///here/Named.qml" => "import QtQml\nQtObject { property string name: 'stand-in' }",
            _ => {
                "import QtQml\nimport Mod\nimport Mod as M\nQtObject { property string all: [named.name, other.name, n].join()\nproperty var named: Named {}\nproperty var other: M.Named {}\nproperty int n: kept.objectName.length\nproperty var kept: Kept { objectName: 'abc' } }"
            }
        };
        Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
    }
    fn list(&self, folder: &str) -> Option<Vec<String>> {
        (folder == "file:///here/").then(|| vec!["Named.qml".into()])
    }
    fn stand_ins(&self, uri: &str) -> Vec<String> {
        if uri == "Mod" { vec!["file:///here/".into()] } else { Vec::new() }
    }
}

#[test]
fn a_stand_in_takes_the_place_of_a_native_type() {
    let e = Engine::new(StandsIn);
    e.register("Mod", &[], &[("Named", &NAMED), ("Kept", &TEST)]);
    let o = e.create("file:///there/Case.qml").unwrap();
    assert_eq!(&*o.get_named("all").unwrap().text(), "stand-in,stand-in,3");
    o.destroy();
    e.shut_down();
}
