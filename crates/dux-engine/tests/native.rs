//! Compare the same QML with and without native programs, including changes made by handlers.
mod common;

#[path = "common/input.rs"]
mod input;

use input::Input;
use std::sync::Arc;

use dux_engine::{Atom, Engine, Value};
use dux_qml::unit::{Op, Tree, Unit};

fn compile(url: &str, source: &str) -> Result<Tree, Vec<dux_qml::Diagnostic>> {
    dux_qml::compile(url, source).map(|unit| unit.tree().expect("a unit can be read"))
}

const URL: &str = "file:///Native.qml";

fn engine(mut unit: Tree, native: bool) -> Engine {
    if !native {
        for f in &mut unit.functions {
            f.native = None;
        }
    }
    let e = Engine::new(Input(Arc::new(Unit::from(&unit))));
    e.on_warning(|err| panic!("{err}"));
    e
}

fn step(seed: &mut u32) {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
}

/// Runs the test in a process of its own with these variables, or gives false in that process.
#[cfg(not(miri))]
fn ran_with(test: &str, vars: &[(&str, &str)]) -> bool {
    let (name, value) = vars[0];
    if std::env::var(name).as_deref() == Ok(value) {
        return false;
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .envs(vars.iter().copied())
        .args(["--exact", test])
        .status()
        .unwrap();
    assert!(status.success());
    true
}

#[test]
fn calls_and_handlers() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int count: 0
            signal selected(int token)
            onSelected: token => record(token)
            function record(n) { count += n }
            function choose(x, y) {
                const scale = y ?? 2
                switch (x) {
                case "mono": return scale
                case "ui": return 0
                default: return Math.round(x * scale)
                }
            }
            function relay(x) { return choose(x) }
            function discarded(x) { record(x) }
            function guarded(x) { record(1); return x.length }
            function fallback(x = 5) { return x }
        }"#,
    )
    .unwrap();
    for f in &unit.functions {
        assert!(f.native.is_some(), "{f:?}");
    }
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let call = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap().text();
        let mut out = Vec::new();
        let mut seed = 12345u32;
        for _ in 0..if cfg!(miri) { 2 } else { 1000 } {
            step(&mut seed);
            let x = Value::Number(f64::from(seed as i32) / 1024.);
            out.push(call("choose", &[x.clone(), (-0.25).into()]));
            out.push(call("relay", &[x]));
            out.push(call("relay", &["mono".into()]));
            out.push(call("selected", &[2.into()]));
            out.push(call("discarded", &[3.into()]));
            out.push(call("guarded", &["abc".into()]));
            out.push(call("fallback", &[]));
            out.push(o.get_named("count").unwrap().text());
        }
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn writes_keep_the_rhs_and_notify_once() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int count: 0
            property int current: 0
            property int mirror: current
            onCurrentChanged: count++
            function local(n) { return current = n }
            function member(n) { return root.current = n }
            function replace(n) { mirror = n }
            function guarded(n) { return (current = n) + mirror }
            function up(n) { return root.current++ }
            function down(n) { const m = n; root.current--; return m }
        }"#,
    )
    .unwrap();
    for f in &unit.functions {
        assert!(f.native.is_some(), "{f:?}");
    }
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let mut out = Vec::new();
        let mut seed = 25u32;
        for i in 0..if cfg!(miri) { 2 } else { 500 } {
            step(&mut seed);
            let n = Value::Number(f64::from(seed as i32) / 128.);
            let name = ["local", "up", "member", "down", "guarded", "replace"][i % 6];
            out.push(e.invoke(&o, name, &[n]).unwrap().unwrap().text());
            for p in ["count", "current", "mirror"] {
                out.push(o.get_named(p).unwrap().text());
            }
        }
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn numeric_bindings_follow_changes_of_type_and_subscriptions() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property var baseSize: 1
            property real scale: 0.62
            property real digitWidth: baseSize * 0.62
            property real halfSize: baseSize / 2
            property real smaller: baseSize - 3
            property var offset: baseSize + 5
            property var copy: baseSize
            property real other: baseSize * scale
            property int changes: 0
            onDigitWidthChanged: changes++
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let input = o.ty().slot(dux_engine::Atom::new("baseSize")).unwrap();
        let mut out = Vec::new();
        let mut seed = 11u32;
        for i in 0..if cfg!(miri) { 4 } else { 1000 } {
            step(&mut seed);
            let value = match i % 19 {
                2 => Value::from("42"),
                8 => Value::Bool(true),
                _ => Value::Number(f64::from(seed as i32) / 1024.),
            };
            o.set(input, value);
            for name in ["digitWidth", "halfSize", "smaller", "offset", "copy", "other", "changes"] {
                out.push(o.get_named(name).unwrap().text());
            }
        }
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn terminal_getters_run_once_even_when_they_throw() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int count: 0
            property var style: ({ get duration() { count++; return 125 },
                                   get bad() { count++; throw Error("bad") } })
            property var same: style
            function getDuration() { return same.duration }
            function getBad() { return style.bad }
            function guarded() { return style.duration + 1 }
            function identity() { return same === style }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let call = |name| e.invoke(&o, name, &[]).unwrap();
        assert!(call("identity").unwrap().truthy());
        assert_eq!(call("getDuration").unwrap().number(), 125.);
        assert!(call("getBad").unwrap_err().message.contains("bad"));
        assert_eq!(call("guarded").unwrap().number(), 126.);
        assert_eq!(o.get_named("count").unwrap().number(), 3.);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn counted_loops_guard_the_entire_body_before_writing() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property QtObject a: QtObject { id: source; property real step: 1.25 }
            property QtObject b: QtObject { id: dest; property int n: 0; property real sum: 0 }
            property int changes: 0
            property int watched: 0
            onWatchedChanged: changes++
            function fill(n, scale) {
                for (let i = 0; i < n; ++i) {
                    dest.n = (source.step + i) * scale
                    dest.sum = dest.sum + dest.n
                }
                return dest.sum
            }
            function observed(n) {
                for (let i = 0; i < n; i++) {
                    dest.sum = dest.sum + 1
                    watched = i + 1
                }
                return changes
            }
        }"#,
    )
    .unwrap();
    for f in unit.functions.iter().filter(|f| f.kind == dux_qml::unit::FunctionKind::Method) {
        assert!(matches!(f.native.as_ref().unwrap().ops[0], dux_qml::unit::Op::Counted(..)));
    }
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let call = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap().number();
        let mut out = vec![];
        let mut seed = 33u32;
        for _ in 0..if cfg!(miri) { 1 } else { 100 } {
            step(&mut seed);
            let n = f64::from(seed % 77) * 0.5;
            let scale = f64::from(seed as i32) / 8.;
            out.push(call("fill", &[n.into(), scale.into()]));
            out.push(call("observed", &[n.into()]));
            out.push(call("fill", &[0.into(), 1.into()]));
        }
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn document_recursion_uses_vm_frames() {
    let u = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int seed: 17
            function count(n) { return n ? 1 + count(n - 1) : 0 }
            function left(n) { return n ? leftStep(n - 1) + 1 : this.seed }
            function leftStep(n) { return n ? left(n - 1) + 1 : this.seed }
            function viaRoot(n) { return n ? 1 + root.viaRoot(n - 1) : this.seed }
            function fail(n) { if (n) return root.fail(n - 1); throw 42 }
            function caught(n) { try { return fail(n) } catch (e) { return e } }
        }"#,
    )
    .unwrap();
    let e = engine(u, true);
    let o = e.create(URL).unwrap();
    let depth = if cfg!(miri) { 3 } else { 5000 };
    let call = |name| e.invoke(&o, name, &[depth.into()]).unwrap().unwrap().number();
    assert_eq!(call("count"), f64::from(depth));
    assert_eq!(call("left"), f64::from(depth + 17));
    assert_eq!(call("viaRoot"), f64::from(depth + 17));
    assert_eq!(call("caught"), 42.);
    assert_eq!(call("count"), f64::from(depth));
    o.destroy();
    e.shut_down();
}

#[test]
fn a_method_writing_the_property_that_called_it_still_has_a_limit() {
    let u = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int go: 0
            onGoChanged: step(go)
            function step(n) { go = n + 1 }
        }"#,
    )
    .unwrap();
    for native in [false, true] {
        let e = engine(u.clone(), native);
        let warnings = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = warnings.clone();
        e.on_warning(move |w| {
            assert!(w.message.contains("Maximum call stack"), "{w}");
            seen.set(seen.get() + 1);
        });
        let o = e.create(URL).unwrap();
        let slot = o.ty().slot(dux_engine::Atom::new("go")).unwrap();
        o.set(slot, 1.);
        assert!((2.0..1000.).contains(&o.num(slot)));
        assert_eq!(warnings.get(), 1);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn native_method_frames_resume_after_calls_and_guards() {
    let u = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int writes: 0
            function even(n) { return n ? odd(n - 1) : true }
            function odd(n) { return n ? root.even(n - 1) : false }
            function invert(n) { return n ? !invert(n - 1) : false }
            function increment(n) { writes = writes + n + 1 }
            function once(n) { if (n) return once(n - 1); increment(n); return true }
            function recurse(n) { return recurse(n + 1) }
            function length(s) { return s.length }
            function empty(s) { return !length(s) }
        }"#,
    )
    .unwrap();
    for f in &u.functions {
        assert!(f.native.is_some(), "{}", f.name);
    }
    let depth = if cfg!(miri) { 3 } else { 5000 };
    for native in [true, false] {
        let e = engine(u.clone(), native);
        let o = e.create(URL).unwrap();
        let call = |name, arg: Value| e.invoke(&o, name, &[arg]).unwrap().unwrap();
        for n in [depth, depth - 1, 0] {
            assert_eq!(call("even", n.into()).truthy(), n % 2 == 0);
            assert_eq!(call("invert", n.into()).truthy(), n % 2 != 0);
        }
        assert!(call("once", depth.into()).truthy());
        assert_eq!(o.get_named("writes").unwrap().number(), 1.);
        assert!(call("empty", "".into()).truthy());
        assert!(!call("empty", "hello".into()).truthy());
        assert!(e.invoke(&o, "empty", &[Value::Null]).unwrap().is_err());
        if !cfg!(miri) {
            let error = e.invoke(&o, "recurse", &[0.into()]).unwrap().unwrap_err();
            assert!(error.message.contains("Maximum call stack"), "{error}");
        }
        assert!(call("even", 0.into()).truthy());
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn plain_instances_keep_their_own_context_and_id() {
    let u = compile(URL, "import QtQml\nQtObject { id: one; property int n: 11 }").unwrap();
    let e = engine(u, true);
    let a = e.create(URL).unwrap();
    let b = e.create(URL).unwrap();
    let second = b.ctx().unwrap();
    let first = a.ctx().unwrap();
    assert!(first == a.ctx().unwrap());
    assert!(first != second);
    assert_eq!(first.id_named(Atom::new("one")).flatten(), Some(a.clone()));
    assert_eq!(second.root(), Some(b.clone()));
    assert_eq!(a.get_named("n").unwrap().number(), 11.);
    a.destroy();
    assert!(first.root().is_none());
    assert!(a.ctx().is_none());
    b.destroy();
    let c = e.create(URL).unwrap();
    c.destroy();
    assert!(c.ctx().is_none());
    e.shut_down();
}

#[test]
fn numeric_reads_of_an_id_follow_the_right_instance() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: row
            property var size: 12
            property QtObject face: QtObject {
                property var copy: row.size
                property var offset: row.size + 1
                property real scaled: row.size * 0.62
                property real shifted: row.later - 1
                property real half: row.size / 2
                property int changes: 0
                onOffsetChanged: changes++
            }
            property real later: size * 2
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let rows = [e.create(URL).unwrap(), e.create(URL).unwrap()];
        let slot = rows[0].ty().slot(dux_engine::Atom::new("size")).unwrap();
        let mut results = Vec::new();
        let mut seed = 7u32;
        for i in 0..if cfg!(miri) { 4 } else { 300 } {
            if i > 0 {
                step(&mut seed);
                let value = match i % 13 {
                    1 => Value::from("23"),
                    2 => Value::Bool(true),
                    _ => Value::Number(f64::from(seed as i32) / 1024.),
                };
                rows[i % 2].set(slot, value);
            }
            for row in &rows {
                let face = row.get_named("face").unwrap().as_object().unwrap();
                for name in ["copy", "offset", "scaled", "shifted", "half", "changes"] {
                    results.push(face.get_named(name).unwrap().text());
                }
            }
        }
        for row in rows {
            row.destroy();
        }
        e.shut_down();
        results
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn sloppy_script_writes_still_obey_qml_properties() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            readonly property int number: 3
            function set(o, n) { return o.number = n }
            function run() {
                const frozen = Object.freeze({number: 1})
                let out = [set(frozen, 2), frozen.number]
                try { set(root, 4) } catch (e) { out.push(e.name, number) }
                try { undefined = 1 } catch (e) { out.push(e.name, e.message) }
                return out.join("|")
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let result = e.invoke(&o, "run", &[]).unwrap().unwrap().text();
        assert_eq!(&*result, r#"2|1|TypeError|3|Error|Invalid write to global property "undefined""#);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn child_supplies_a_required_default_property() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            component Wrapper: QtObject { required default property QtObject content }
            property Wrapper box: Wrapper { QtObject { objectName: "child" } }
            property string name: box.content.objectName
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let o = e.create(URL).unwrap();
    assert_eq!(&*o.get_named("name").unwrap().text(), "child");
}

#[test]
fn implicit_and_explicit_components_keep_their_scope_and_status() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: row
            property int height: 38
            property Component implicitCell: QtObject {
                required property int gap
                property int size: row.height + gap
            }
            property Component explicitCell: Component {
                QtObject { property int size: row.height }
            }
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let a = e.create(URL).unwrap();
    let b = e.create(URL).unwrap();
    b.assign(b.ty().slot(dux_engine::Atom::new("height")).unwrap(), 41.into()).unwrap();
    for (row, n) in [(&a, 38.), (&b, 41.)] {
        for (name, gap) in [("implicitCell", 2.), ("explicitCell", 0.)] {
            let c = row.get_named(name).unwrap().as_object().unwrap();
            assert_eq!(&*c.get_named("url").unwrap().text(), URL);
            assert_eq!(c.get_named("status").unwrap().number(), 1.);
            let mut body = dux_engine::builtin::begin(&c, None, None).unwrap();
            if gap != 0. {
                let slot = body.root().ty().slot(dux_engine::Atom::new("gap")).unwrap();
                body.init(slot, gap.into()).unwrap();
            }
            let child = body.finish().unwrap();
            assert_eq!(child.get_named("size").unwrap().number(), n + gap);
            child.destroy();
        }
    }
    e.on_warning(|e| assert!(e.message.contains("Required property gap"), "{e}"));
    let c = a.get_named("implicitCell").unwrap().as_object().unwrap();
    let call = |args: &[Value]| e.invoke(&c, "createObject", args).unwrap().unwrap();
    assert!(matches!(call(&[]), Value::Null));
    assert_eq!(c.get_named("status").unwrap().number(), 3.);
    assert!(dux_engine::builtin::component_message(&c).is_some());
    let fields = e.js().object(&[("gap", 4.into())]);
    let child = call(&[Value::Null, fields]).as_object().unwrap();
    assert_eq!(c.get_named("status").unwrap().number(), 1.);
    assert!(dux_engine::builtin::component_message(&c).is_none());
    assert_eq!(child.get_named("size").unwrap().number(), 42.);
    child.destroy();
    a.destroy();
    b.destroy();
    e.shut_down();
}

#[test]
fn tile_geometry_tracks_the_current_parent_in_order() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property QtObject first: QtObject {
                property real width: 104
                property var height: 80
                property string title: "first"
            }
            property QtObject second: QtObject {
                property string title: "second"
                property var height: 72
                property real width: 96
            }
            property QtObject parent: first
            property real y: (parent.height - height) / 2
            property real height: width
            property real width: parent.width / 4
            property real copyWidth: parent.width
            property real copyAgain: copyWidth
            property string name: parent.title
            property int changes: 0
            onYChanged: changes++
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let mut out = Vec::new();
        for _ in 0..2 {
            let tile = e.create(URL).unwrap();
            let objects = ["first", "second"].map(|name| tile.get_named(name).unwrap().as_object().unwrap());
            let slot = |o: &dux_engine::Obj, name| o.ty().slot(dux_engine::Atom::new(name)).unwrap();
            let mut seed = 17u32;
            for i in 0..if cfg!(miri) { 5 } else { 400 } {
                step(&mut seed);
                let o = &objects[(seed >> 31) as usize];
                let n = f64::from(seed as i32) / 512.;
                match i % 5 {
                    0 => tile.assign(slot(&tile, "parent"), Value::Object(o.clone())).unwrap(),
                    1 => o.set(slot(o, "height"), n.to_string()),
                    2 => o.set(slot(o, "width"), n),
                    3 => o.set(slot(o, "height"), n),
                    _ => o.set(slot(o, "title"), n.to_string()),
                }
                for name in ["y", "width", "height", "name", "changes", "copyWidth", "copyAgain"] {
                    out.push(tile.get_named(name).unwrap().text());
                }
            }
            tile.destroy();
        }
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn shared_singleton_reads_follow_changes_and_keep_effects_per_instance() {
    let unit = compile(
        URL,
        r#"import QtQml
        import Local
        QtObject {
            property QtObject theme: Theme
            property real scaled: Theme.gap * 1.5
            property real left: -Theme.gap
            property bool animate: !Theme.reduceMotion
            property int serial: Theme.ticket()
            property int changes: 0
            onScaledChanged: changes++
            function testScope(v) {
                const first = Theme
                const before = Theme.gap
                Theme.gap = v
                return first === Theme && Theme.gap === v && before !== v
            }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        e.register_embedded(
            "Local",
            "Theme",
            "file:///Theme.qml",
            r#"pragma Singleton
            import QtQml
            QtObject {
                property real gap: 5
                property bool reduceMotion: false
                property var issued: ({ n: 0 })
                function ticket() { return ++issued.n }
            }"#,
        );
        let first = e.create(URL).unwrap();
        assert!(e.invoke(&first, "testScope", &[6.into()]).unwrap().unwrap().truthy());
        assert!(e.invoke(&first, "testScope", &[5.into()]).unwrap().unwrap().truthy());
        let theme = first.get_named("theme").unwrap().as_object().unwrap();
        let gap = theme.ty().slot(dux_engine::Atom::new("gap")).unwrap();
        let motion = theme.ty().slot(dux_engine::Atom::new("reduceMotion")).unwrap();
        let mut rows = vec![first];
        let mut results = Vec::new();
        let mut seed = 49u32;
        for i in 0..if cfg!(miri) { 3 } else { 60 } {
            step(&mut seed);
            let n = f64::from(seed % 97) - 48.;
            theme.set_together(&[(gap, Value::Number(n)), (motion, Value::Bool(i % 3 == 0))]);
            rows.push(e.create(URL).unwrap());
            for row in &rows {
                let read = |name| row.get_named(name).unwrap().number();
                assert_eq!(read("scaled"), n * 1.5);
                assert_eq!(read("left"), -n);
                assert_eq!(row.get_named("animate").unwrap().truthy(), i % 3 != 0);
                results.push((read("serial"), read("changes")));
            }
            assert_eq!(rows.last().unwrap().get_named("serial").unwrap().number(), f64::from(i + 2));
            if rows.len() > 5 {
                rows.remove(0).destroy();
            }
        }
        for row in rows {
            row.destroy();
        }
        e.shut_down();
        results
    };
    assert_eq!(run(true), run(false));
}

// Qt 6.12, including the value seen by the handler connected before the
// binding and the first change seen by the later connection.
#[test]
fn lazy_boundaries() {
    let unit = compile(URL, include_str!("fixtures/lazy.qml")).unwrap();
    for native in [false, true] {
        let e = engine(unit.clone(), native);
        let root = e.create(URL).unwrap();
        assert_eq!(&*root.get_named("log").unwrap().text(), "old8 late14 watch8 end14 calls1");
        root.destroy();
        e.shut_down();
    }
}

#[test]
fn delegate_record_reads() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int hits: 0
            property var item: ({ type: "app", data: { id: 7 }, counts: { "/tmp": 4 } })
            property var special: ({
                get data() { ++hits; return { id: 9 } },
                get bad() { ++hits; throw Error("read failed") }
            })
            property var tricky: ({ toString() { ++hits; return "X" } })
            function stringify() { return String(tricky) + item.data.missing.name }
            function count(input, path) { return input?.counts?.[path] ?? -1 }
            function active() { return root.item?.data?.active === true }
            function read(input) { return input?.data?.id ?? -1 }
            function checked(input, key) { return input?.[key]?.id ?? -1 }
            function first() { return root.item?.data ?? null }
            function same(input) { return input === item.data }
            function inherited() { return Object.create(special) }
            function indirect() { return new Proxy({}, { get(target, key) { ++hits; return { id: 8 } } }) }
            function change(n) { item = n % 3 ? { data: { active: n % 2 === 1, id: n } } : null }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name, args: &[Value]| e.invoke(&o, name, args).unwrap();
        let item = o.get_named("item").unwrap();
        assert_eq!(invoke("count", &[item.clone(), "/tmp".into()]).unwrap().number(), 4.);
        assert_eq!(invoke("count", &[item, "missing".into()]).unwrap().number(), -1.);
        assert!(!invoke("active", &[]).unwrap().truthy());
        assert!(invoke("same", &[invoke("first", &[]).unwrap()]).unwrap().truthy());
        let special = o.get_named("special").unwrap();
        assert_eq!(invoke("read", std::slice::from_ref(&special)).unwrap().number(), 9.);
        assert_eq!(invoke("read", &[invoke("inherited", &[]).unwrap()]).unwrap().number(), 9.);
        assert_eq!(invoke("checked", &[special.clone(), "data".into()]).unwrap().number(), 9.);
        assert!(invoke("checked", &[special, "bad".into()]).unwrap_err().message.contains("read failed"));
        assert_eq!(invoke("read", &[invoke("indirect", &[]).unwrap()]).unwrap().number(), 8.);
        assert_eq!(o.get_named("hits").unwrap().number(), 5.);
        assert!(invoke("stringify", &[]).is_err());
        assert_eq!(o.get_named("hits").unwrap().number(), 6.);
        for n in 0..if cfg!(miri) { 3 } else { 50 } {
            invoke("change", &[n.into()]).unwrap();
            assert_eq!(invoke("active", &[]).unwrap().truthy(), n % 3 != 0 && n % 2 == 1);
            let item = o.get_named("item").unwrap();
            assert_eq!(invoke("read", &[item]).unwrap().number(), if n % 3 == 0 { -1. } else { f64::from(n) });
        }
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn fallback_precedes_the_first_effect_on_each_path() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int hits: 0
            function bump(n) { ++hits; return n }
            function label(n) {
                if (n === 0) return 42
                if (n === 1) return bump(3)
                if (n === 2) return bump(bump(4)) + 1
                hits = n
                return bump(n) + 2
            }
        }"#,
    )
    .unwrap();
    assert!(unit.functions.iter().all(|f| f.native.is_some()));
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        for (n, result, hits) in [(0, 42, 0), (1, 3, 1), (2, 5, 3), (8, 10, 9)] {
            let v = e.invoke(&o, "label", &[n.into()]).unwrap().unwrap();
            assert_eq!(v.number(), f64::from(result));
            assert_eq!(o.get_named("hits").unwrap().number(), f64::from(hits));
        }
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn delegate_literals_are_fresh_and_define_own_fields() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int hits: 0
            property var label: ({ text: "file" })
            function install() {
                Object.defineProperty(Object.prototype, "rowPath", {
                    set: function(v) { ++hits }, configurable: true
                })
            }
            function record(n) {
                return ({ rowPath: n, "label": label, child: { name: n }, rowPath: n+1 })
            }
            function targets() { return [root, label, null, undefined] }
            function empty(input) { return input ?? [] }
            function check(a, b, c, d, x, y, n) {
                return a !== b && a.label === label && a.child !== b.child && a.child.name === n
                    && a.rowPath === n+1 && Object.keys(a).join(",") === "rowPath,label,child"
                    && c !== d && c.length === 4 && c[0] === root && c[1] === label
                    && c[2] === null && 3 in c && c[3] === undefined
                    && x !== y && Array.isArray(x) && x.length === 0 && empty(c) === c
            }
            function proto() { return ({ __proto__: { name: "yes" } }).name }
            function holes() { return !(0 in [,]) }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap();
        invoke("install", &[]);
        for n in 0..if cfg!(miri) { 1 } else { 100 } {
            let a = invoke("record", &[n.into()]);
            let b = invoke("record", &[n.into()]);
            let c = invoke("targets", &[]);
            let d = invoke("targets", &[]);
            let x = invoke("empty", &[Value::Null]);
            let y = invoke("empty", &[]);
            assert!(invoke("check", &[a, b, c, d, x, y, n.into()]).truthy());
        }
        assert_eq!(o.get_named("hits").unwrap().number(), 0.);
        assert!(matches!(invoke("proto", &[]), Value::String(s) if &*s == "yes"));
        assert!(invoke("holes", &[]).truthy());
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn tentative_method_returns_only_before_the_first_effect() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int hits: 0
            property var box: ({ get value() { ++hits; return 7 } })
            function choose(n) {
                if (n < 3) return n + 1
                return box.value
            }
            function write(n) {
                if (n < 3) return 1
                hits = hits + 1
                return 2
            }
            function label(n) { return root.choose(n) + root.write(n) }
            function local(n) { return choose(n) + write(n) }
            function nested(n) { return local(n) }
            function outer(n) { return root.label(n) + 1 }
            function missing(n) { return root.choose(n) + box.missing.name }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let mut hits = 0;
        for i in 0..if cfg!(miri) { 2 } else { 100 } {
            let n = i * 17 % 13;
            let invoke = |name| e.invoke(&o, name, &[n.into()]).unwrap();
            for name in ["label", "local", "nested", "outer"] {
                let value = invoke(name).unwrap();
                let expected = if n < 3 {
                    n + 2
                } else {
                    hits += 2;
                    9
                };
                assert_eq!(value.number(), f64::from(expected + i32::from(name == "outer")));
            }
            assert!(invoke("missing").is_err());
            hits += i32::from(n >= 3);
            assert_eq!(o.get_named("hits").unwrap().number(), f64::from(hits));
        }
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn early_return_can_ignore_but_never_expose_an_unwrapped_argument() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int hits: 0
            function paint(text, plain, color) {
                if (plain) return text
                return color.r
            }
            function label(text, plain, color) {
                if (plain) return text
                hits = hits + 1
                return color.r
            }
            function guarded(text, plain, color) {
                return root.paint(text, plain, color) + "!"
            }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let mut output = Vec::new();
        for i in 0..if cfg!(miri) { 2 } else { 128 } {
            let c = dux_engine::color::parse(&format!("#{:02x}2345", (i * 73) % 256)).unwrap();
            let args = ["row".into(), Value::Bool(i % 2 == 0), Value::Color(c)];
            for name in ["paint", "label", "guarded"] {
                output.push(e.invoke(&o, name, &args).unwrap().unwrap().text());
            }
            assert_eq!(o.get_named("hits").unwrap().number(), f64::from((i + 1) / 2));
        }
        o.destroy();
        e.shut_down();
        output
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn column_lookup_guards_the_array_predicate_and_tracks_the_source() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int hits: 0
            property var columns: [{id: "size", align: 1}, {id: "modified", align: 2}]
            property string selected: "modified"
            property int alignment: root.specFor(selected)?.align ?? 0
            function specFor(id) { return columns.find(row => row.id === id) ?? null }
            function read(id) { return root.specFor(id)?.align ?? 0 }
            function replace() { columns = [{id: "modified", align: 9}] }
            function installGetter() {
                columns = [{id: "modified", align: 9}, {get id() { ++hits; return "g" }, align: 7}]
            }
            function shadow() {
                columns.find = () => { ++hits; return {align: 4} }
            }
            function hole() { columns = [{id: "modified", align: 5}, ,] }
            function patched() {
                Array.prototype.find = function() { ++hits; return {align: 6} }
            }
        }"#,
    )
    .unwrap();
    assert!(
        unit.functions
            .iter()
            .filter_map(|f| f.native.as_ref())
            .any(|p| p.ops.iter().any(|op| matches!(op, dux_qml::unit::Op::FindField(..))))
    );
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name| e.invoke(&o, name, &[]).unwrap().unwrap();
        let read = |id: &str| e.invoke(&o, "read", &[id.into()]).unwrap().map(|v| v.number());
        let hits = || o.get_named("hits").unwrap().number();
        let alignment = || o.get_named("alignment").unwrap().number();
        assert_eq!(alignment(), 2.);
        for i in 0..if cfg!(miri) { 3 } else { 180 } {
            let (key, value) = [("size", 1.), ("modified", 2.), ("missing", 0.)][i * 17 % 3];
            assert_eq!(read(key).unwrap(), value);
        }
        invoke("replace");
        assert_eq!(alignment(), 9.);
        invoke("installGetter");
        assert_eq!(hits(), 0.);
        assert_eq!(read("g").unwrap(), 7.);
        assert_eq!(hits(), 1.);
        invoke("shadow");
        assert_eq!(read("modified").unwrap(), 4.);
        assert_eq!(hits(), 2.);
        invoke("hole");
        assert!(read("missing").is_err());
        invoke("patched");
        assert_eq!(read("modified").unwrap(), 6.);
        assert_eq!(hits(), 3.);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn launcher_initial_keeps_utf16_and_replaced_methods() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int hits: 0
            function upper(text, i) { return text.charAt(i).toUpperCase() }
            function lower(text) { return text.toLowerCase() }
            function trimmed(text) { return text.trim() }
            function replace() {
                Object.defineProperty(String.prototype, "charAt", {
                    get() { ++hits; return function() { return "ok" } }
                })
            }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let mut output = Vec::new();
        for s in ["app", "ßeta", "🎛file", "ΣΟΣ", ""] {
            for index in [-1., 0., 0.5, 1., 2., 30.] {
                output.push(e.invoke(&o, "upper", &[s.into(), Value::Number(index)]).unwrap().unwrap().text());
            }
            output.push(e.invoke(&o, "lower", &[s.into()]).unwrap().unwrap().text());
            let spaced = format!("\u{85}\u{feff} {s}\n\u{a0}");
            for text in [spaced.as_str(), spaced[2..].trim_end(), &spaced[2..]] {
                output.push(e.invoke(&o, "trimmed", &[text.into()]).unwrap().unwrap().text());
            }
        }
        e.invoke(&o, "replace", &[]).unwrap().unwrap();
        let text = e.invoke(&o, "upper", &["app".into(), 0.into()]).unwrap().unwrap().text();
        assert_eq!(&*text, "OK");
        assert_eq!(o.get_named("hits").unwrap().number(), 1.);
        o.destroy();
        e.shut_down();
        output
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn push_adds_once_to_any_array() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property var all: []
            property int hits: 0
            function add(v) { return all.push(v) }
            function use(n) {
                all = [[], [,], Object.freeze([1]), Object.assign([], {push: () => ++hits}), {length: 2, push: [].push}][n]
                if (n === 1) all.length = 5e6
            }
            function replace() { Array.prototype.push = function(v) { ++hits; return this.length } }
            function shown() { return Object.keys(all).join() + all.length + String(all[all.length - 1]) + hits }
        }"#,
    )
    .unwrap();
    assert!(unit.functions.iter().find(|f| &*f.name == "add").unwrap().native.is_some());
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name, args: &[Value]| {
            e.invoke(&o, name, args).unwrap().map_or_else(|e| e.to_string(), |v| v.text().to_string())
        };
        let mut out = Vec::new();
        for n in [0, 1, 2, 3, 4, 0] {
            invoke("use", &[n.into()]);
            for v in ["é".into(), 2.5.into(), true.into(), Value::Null, o.clone().into()] {
                out.push(invoke("add", &[v]));
                out.push(invoke("shown", &[]));
            }
            if out.len() == 50 {
                invoke("replace", &[]);
            }
        }
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn long_texts_cross_to_the_vm_and_back_unchanged() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property var held: ({ text: "" })
            property string log
            function hold(text) { held = { text: text } }
            function at(name, a, b) {
                log = "";
                let r = [];
                if (name === "slice") r = [held.text.slice(a, b), held.text.slice(a), held.text.slice()];
                if (name === "substring") r = [held.text.substring(a, b), held.text.substring(a), held.text.substring()];
                if (name === "charCodeAt") r = [held.text.charCodeAt(a), held.text.charCodeAt()];
                if (name === "charAt") r = [held.text.charAt(a), held.text.charAt()];
                if (name === "indexOf") r = [held.text.indexOf("7"), held.text.indexOf("é"), held.text.includes("7")];
                return JSON.stringify(r) + held.text.length;
            }
            function walk(text) {
                log = "";
                let sum = 0;
                for (let i = 0; i < held.text.length; i += 2) {
                    const n = parseInt(held.text.slice(i, i + 2), 16);
                    sum += Number.isFinite(n) ? n : text.lastIndexOf("a", i);
                }
                return sum;
            }
            function grow(text) {
                log = "";
                const o = { text: text };
                let r = "";
                for (let i = 0; i < 5; i++) {
                    o.text += i;
                    r += o.text.length + o.text.slice(-3) + o.text.lastIndexOf("" + i) + ";";
                }
                return r + (o.text === text + "01234");
            }
            function replace() { String.prototype.slice = function() { return "mine" } }
        }"#,
    )
    .unwrap();
    let hex = "0123456789abcdef".repeat(40);
    let texts = [hex[..20].to_string(), hex.clone(), format!("{hex}éж{hex}"), hex.replace('7', "z"), String::new()];
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let call = |name: &str, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap().text().to_string();
        let mut output = Vec::new();
        for text in &texts {
            call("hold", &[text.as_str().into()]);
            for name in ["slice", "substring", "charCodeAt", "charAt", "indexOf"] {
                for a in [0., -0., 3., 5.9, -4., -0.5, 641., 1e9, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                    for b in [0., 2., -3., 30.5, 1e9, f64::NAN, f64::NEG_INFINITY] {
                        output.push(call("at", &[name.into(), Value::Number(a), Value::Number(b)]));
                    }
                }
            }
            output.push(call("walk", &[text.as_str().into()]));
            output.push(call("grow", &[text.as_str().into()]));
        }
        call("replace", &[]);
        output.push(call("at", &["slice".into(), 1.into(), 2.into()]));
        o.destroy();
        e.shut_down();
        output
    };
    let (compiled, vm) = (run(true), run(false));
    for (i, (a, b)) in compiled.iter().zip(&vm).enumerate() {
        assert_eq!(a, b, "call {i}");
    }
    assert!(compiled.last().unwrap().contains("mine"));
}

/// Counted by what the VM holds once code has kept every text it read.
#[test]
fn a_long_text_goes_to_the_vm_once_a_turn() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property string text
            property string a: 1 + text
            property string b: 2 + text
            property string c: 3 + text
            property string d: 4 + text
            property string e: 5 + text
            property var any: text
            property var kept: []
            signal told(string text)
            onTold: text => kept.push(text)
            function give(): string { return text }
            function take(text: string) { kept.push(text) }
            function byName() { for (let i = 0; i < 50; ++i) kept.push(text) }
            function byObject() { for (let i = 0; i < 50; ++i) kept.push(root.text) }
            function byVar() { for (let i = 0; i < 50; ++i) kept.push(any) }
            function byResult() { for (let i = 0; i < 50; ++i) kept.push(give()) }
            function byArgument() { for (let i = 0; i < 50; ++i) take(text) }
            function bySignal() { for (let i = 0; i < 50; ++i) told(text) }
            function byTurns() { for (let i = 0; i < 10; ++i) kept.push(a, b, c, d, e) }
            function forget() { kept = [] }
            function length() { return kept.reduce((n, t) => n + t.length, 0) }
        }"#,
    )
    .unwrap();
    // The second is not ASCII.
    for text in ["the quick brown fox ".repeat(1000), "größer und kürzer ".repeat(1000)] {
        for native in [true, false] {
            let e = engine(unit.clone(), native);
            let o = e.create(URL).unwrap();
            o.set(o.ty().slot(Atom::new("text")).unwrap(), text.as_str());
            let call = |name: &str| e.invoke(&o, name, &[]).unwrap().unwrap();
            let letters = text.encode_utf16().count();
            for name in ["byName", "byObject", "byVar", "byResult", "byArgument", "bySignal", "byTurns"] {
                let texts = if name == "byTurns" { 5 } else { 1 };
                call("forget");
                e.poll();
                e.js().collect_garbage();
                let before = e.js().heap_bytes();
                call(name);
                e.js().collect_garbage();
                let copies = e.js().heap_bytes().saturating_sub(before) / (2 * letters);
                assert_eq!(call("length").number(), (50 * (letters + texts / 5)) as f64, "{name}");
                assert!(copies <= texts, "{name}, native code: {native}: {copies} copies");
            }
            o.destroy();
            e.shut_down();
        }
    }
}

#[test]
fn a_long_text_that_code_adds_to_stays_the_same_for_others() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property string text
            property string other
            property var any
            function same(a, b) { return a === b ? "" : "wrong " }
            function run(old) {
                let r = "", t = text
                t += ""; t += "x"; t += "y"
                r += same(text, old) + same(root.text, old) + same(t, old + "xy")
                let u = ""; u += root.text; u += "x"; u += 1
                r += same(text, old) + same(root.text, old) + same(u, old + "x1")
                // One that grows is given away in between.
                let v = ""
                for (let i = 0; i < 3; ++i) {
                    v += old; other = v; any = v
                    const now = other
                    v += "x"
                    r += same(other, now) + same(any, now) + same(v, now + "x") + same(root.other + "x", v)
                }
                // It changes while it is read.
                let read = []
                for (let i = 0; i < 40; ++i) { read.push(text); text += i % 10 }
                for (let i = 0; i < 40; ++i) r += same(read[i].length, old.length + i) + same(read[i].slice(0, old.length), old)
                text = old
                return r + same(text, old)
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        for text in ["0123456789abcdef".repeat(40), "größer ж ".repeat(60), "0123456789\u{10ffff}".repeat(40)] {
            o.set(o.ty().slot(Atom::new("text")).unwrap(), text.as_str());
            for _ in 0..2 {
                assert_eq!(&*e.invoke(&o, "run", &[text.as_str().into()]).unwrap().unwrap().text(), "");
            }
            assert_eq!(&*o.get_named("text").unwrap().text(), text);
            e.poll();
        }
        o.destroy();
        e.shut_down();
    }
}

/// The VM lets such a text grow in place. Compiled, each round would copy all of it.
#[test]
fn a_text_that_grows_in_a_loop_is_left_to_the_vm() {
    let loops = "for (let i = 0; i < rounds; i++)";
    for (body, how, expected) in [
        (format!("let s = ''; {loops} s += 12; result = s"), "vm", "12".repeat(1000)),
        ("let s = ''; while ((s += 12).length < rounds); result = s".into(), "vm", "12".repeat(500)),
        (format!("if (rounds > 5) {{ let s = ''; {loops} s += 12; result = s }}"), "partly", "12".repeat(1000)),
        // These stay short.
        (format!("let s = 0; {loops} s += 12; result = s"), "compiled", "12000".into()),
        (format!("let s; {loops} {{ let row = 'r'; row += i; s = row }} result = s"), "compiled", "r999".into()),
        (format!("let s; {loops} {{ var row = 'r'; row += i; s = row }} result = s"), "compiled", "r999".into()),
    ] {
        let source = format!(
            "import QtQml
            QtObject {{ property int rounds; property string result; onRoundsChanged: {{ {body} }} }}"
        );
        let unit = compile(URL, &source).unwrap();
        let ran = match &unit.functions[0].native {
            None => "vm",
            Some(n) if n.ops.contains(&Op::Leave) => "partly",
            Some(_) => "compiled",
        };
        assert_eq!(ran, how, "{body}");
        let e = engine(unit, true);
        let o = e.create(URL).unwrap();
        o.set(o.ty().slot(Atom::new("rounds")).unwrap(), 1000);
        assert_eq!(&*o.get_named("result").unwrap().text(), expected, "{body}");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn no_long_text_is_held_between_turns() {
    let unit = compile(
        URL,
        "import QtQml
        QtObject { property string text; function read() { return text.length + text.lastIndexOf('x') } }",
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let read = |e: &Engine, o: &dux_engine::Obj| {
            let text: std::rc::Rc<str> = "0123456789abcdef".repeat(40).into();
            o.set(o.ty().slot(Atom::new("text")).unwrap(), text.clone());
            e.invoke(o, "read", &[]).unwrap().unwrap();
            o.set(o.ty().slot(Atom::new("text")).unwrap(), "");
            std::rc::Rc::downgrade(&text)
        };
        let held = read(&e, &o);
        assert!(held.upgrade().is_some());
        e.poll();
        assert!(held.upgrade().is_none());
        // The last calls of a turn come after its garbage is collected.
        let late = std::rc::Rc::new(std::cell::OnceCell::new());
        let (inner, target, told) = (e.clone(), o.clone(), late.clone());
        e.after_turn(move || told.set(read(&inner, &target)).unwrap());
        e.poll();
        assert!(late.get().unwrap().upgrade().is_none());
        o.destroy();
        e.shut_down();
    }
}

/// A property can't hold one, so what comes back isn't the string that went in.
#[test]
fn half_a_surrogate_pair_in_a_long_text_is_replaced_in_the_property_only() {
    let source = r#"import QtQml
        QtObject {
            property string text
            function run(rest) {
                let r = ""
                for (const half of ["\ud800", "\udc00"])
                    for (const mine of [half + rest, rest + half, rest + half + rest]) {
                        const at = mine.indexOf(half)
                        for (let i = 0; i < 4; ++i) {
                            text = mine
                            if (text === mine || text.length !== mine.length) r += "kept "
                            if (text.charCodeAt(at) !== 0xfffd || text !== mine.replace(half, "\ufffd")) r += "not replaced "
                            if (mine.charCodeAt(at) !== half.charCodeAt(0)) r += "changed "
                        }
                    }
                return r
            }
        }"#;
    let unit = compile(URL, source).unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        for rest in ["0123456789abcdef".repeat(40), "größer ж ".repeat(4000)] {
            assert_eq!(&*e.invoke(&o, "run", &[rest.into()]).unwrap().unwrap().text(), "", "native code: {native}");
        }
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn month_cell_arrays_keep_holes_getters_and_explicit_undefined_distinct() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int hits: 0
            property var days: [[], ["a", "b", "c"], null, undefined, , []]
            property int index: 0
            property var dots: days[index] ?? []
            property bool active: dots.length > 0
            property int extra: Math.max(0, dots.length - 2)
            function setup() {
                const proto = Object.create(Array.prototype)
                for (const key of ["3", "4", "-1", "0.5", "4294967295"])
                    Object.defineProperty(proto, key, {get() { ++hits; return [1] }})
                Object.setPrototypeOf(days, proto)
                Object.defineProperty(days, "5", {get() { ++hits; return [1, 2, 3, 4] }})
            }
            function size(i) { return (days[i] ?? []).length + 1 }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let mut output = Vec::new();
        for i in [0, 1, 2, 3, 4, 5, 10, 1] {
            o.set(o.ty().slot(Atom::new("index")).unwrap(), i);
            output.push(o.get_named("active").unwrap().truthy() as i32);
            output.push(o.get_named("extra").unwrap().number() as i32);
        }
        e.invoke(&o, "setup", &[]).unwrap().unwrap();
        for i in [3., 4., 5., -1., 0.5, 4294967295.] {
            let size = e.invoke(&o, "size", &[Value::Number(i)]).unwrap().unwrap().number();
            output.push(size as i32);
        }
        assert_eq!(o.get_named("hits").unwrap().number(), 5.);
        o.destroy();
        e.shut_down();
        output
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn month_cell_date_fields_use_the_vm_clock_and_respect_replacements() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property date day: new Date(0)
            property date other: new Date(1)
            property bool selected: root.sameDay(day, other)
            property int hits: 0
            function sameDay(a, b) {
                return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate()
            }
            function year() { return day.getUTCFullYear() }
            function local() { return day.getMonth() * 100 + day.getDate() }
            function change() { day.setUTCDate(9) }
            function swap() { Date.prototype.getUTCFullYear = Date.prototype.getUTCDate }
            function replace() {
                Object.defineProperty(Date.prototype, "getUTCFullYear", {
                    get() { ++hits; return function() { return 42 } }
                })
            }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |method| e.invoke(&o, method, &[]).unwrap().unwrap();
        let mut output = Vec::new();
        for ms in [-2208988800000., -1., 0., 951840000000., 1710053999000., 1730613600000., f64::NAN, 0.] {
            o.set(o.ty().slot(Atom::new("day")).unwrap(), Value::Date(ms));
            output.push(invoke("year").text());
            output.push(invoke("local").text());
            output.push(o.get_named("selected").unwrap().text());
        }
        invoke("change");
        assert_eq!(invoke("year").number(), 1970.);
        invoke("swap");
        assert_eq!(invoke("year").number(), 9.);
        invoke("replace");
        assert_eq!(invoke("year").number(), 42.);
        assert_eq!(o.get_named("hits").unwrap().number(), 1.);
        o.destroy();
        e.shut_down();
        output
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn calendar_comparisons_observe_swapped_getters_short_circuits_and_copies() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property date a: new Date(2000, 0, 1)
            property date b: new Date(2000, 0, 2)
            property int calls: 0
            property var saved
            function equal(x, y) {
                return x.getFullYear() === y.getFullYear() && x.getMonth() === y.getMonth() && x.getDate() === y.getDate()
            }
            function check() { return root.equal(a, root.b) }
            function swap() { Date.prototype.getDate = Date.prototype.getMonth }
            function change(x, y) { saved = x; x.setTime(1); return y.getTime() }
            function copies() { return root.change(a, a) === a.getTime() && saved.getTime() === 1 }
            function replace() {
                Object.defineProperty(Date.prototype, "getDate", {
                    get() { ++calls; return function() { return this.getTime() } }
                })
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |method| e.invoke(&o, method, &[]).unwrap().unwrap();
        assert_eq!(&*invoke("check").text(), "false");
        assert_eq!(&*invoke("copies").text(), "true");
        invoke("swap");
        assert_eq!(&*invoke("check").text(), "true");
        invoke("replace");
        assert_eq!(&*invoke("check").text(), "false");
        assert_eq!(o.get_named("calls").unwrap().number(), 2.);
        o.set(o.ty().slot(Atom::new("b")).unwrap(), Value::Date(f64::NAN));
        assert_eq!(&*invoke("check").text(), "false");
        assert_eq!(o.get_named("calls").unwrap().number(), 2.);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn date_arithmetic_respects_own_methods_and_copies() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property date first: new Date(0)
            property int calls: 0
            function move(d, step) {
                d.setUTCDate(d.getUTCDate() + step)
                return d.getTime()
            }
            function advance(step) {
                const d = new Date(first)
                return move(d, step)
            }
            function same(a, b) { return a.getUTCDate() === b.getUTCDate() }
            function check() {
                const a = new Date(first)
                const b = new Date(first)
                const bad = new Date(NaN)
                const ok = same(a, b) && !same(bad, bad)
                Object.defineProperty(b, "getUTCDate", { value: () => 9 })
                const own = same(a, b)
                Object.defineProperty(a, "getUTCDate", { value: () => { ++calls; return 3 } })
                const moved = move(a, 2)
                Object.defineProperty(a, "setUTCDate", { value: () => { ++calls; return 0 } })
                return [ok, own, moved, move(a, 5), same(a, b), calls, first.getTime()].join("/")
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        for n in [-2., 0., 1., 31., 366.] {
            let value = e.invoke(&o, "advance", &[Value::Number(n)]).unwrap().unwrap();
            assert_eq!(value.number(), n * 86_400_000.);
        }
        let value = e.invoke(&o, "check", &[]).unwrap().unwrap();
        assert_eq!(value.text().as_ref(), "true/false/345600000/345600000/false/4/0");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn required_roles_follow_detach_and_restore_independently() {
    let unit = compile(
        URL,
        r#"import QtQml
        import QtQml.Models
        Instantiator {
            model: ListModel { ListElement { first: "one"; second: 12; flag: true } }
            delegate: QtObject {
                required property string first
                required property int second
                required property bool flag
                required property int index
                property string summary: first + second + flag + index
            }
            function update(s, n) { model.set(0, { first: s, second: n, flag: false }) }
        }"#,
    )
    .unwrap();
    for native in [false, true] {
        let e = engine(unit.clone(), native);
        let o = common::Root(e.create(URL).unwrap());
        let item = o.obj(o.ty().slot(Atom::new("object")).unwrap()).unwrap();
        let slot = |name| item.ty().slot(Atom::new(name)).unwrap();
        let summary = || item.get(slot("summary")).text();
        assert_eq!(&*summary(), "one12true0");
        let first = slot("first");
        let saved = item.binding(first).unwrap();
        item.assign(first, "override".into()).unwrap();
        e.invoke(&o, "update", &["two".into(), 14.75.into()]).unwrap().unwrap();
        assert_eq!(&*summary(), "override14false0");
        saved.restore();
        assert_eq!(&*summary(), "two14false0");
        e.invoke(&o, "update", &["three".into(), 16.into()]).unwrap().unwrap();
        assert_eq!(&*summary(), "three16false0");
    }
}

#[test]
fn model_data_keeps_the_original_single_role() {
    let unit = compile(
        URL,
        r#"import QtQml
        import QtQml.Models
        Instantiator {
            model: ListModel { ListElement { first: 3 } }
            delegate: QtObject {
                required property var modelData
                required property var model
                required property int first
            }
            function check() {
                model.setProperty(0, "second", 19)
                const old = object.modelData
                object.model.modelData = 13
                return [old, object.modelData, object.first, model.get(0).first].join(",")
            }
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let o = common::Root(e.create(URL).unwrap());
    assert_eq!(&*e.invoke(&o, "check", &[]).unwrap().unwrap().text(), "3,13,13,13");
}

#[test]
fn date_construction_and_immediate_locale_formatting_match_bytecode() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property int hits: 0
            function stamp(ms) { return format(new Date(ms), new Date()) }
            function format(d, now) { return d.toLocaleString(Qt.locale(), Locale.ShortFormat) }
            function day(ms) { return new Date(ms).toLocaleDateString(Qt.locale(), Locale.LongFormat) }
            function time(ms) { return new Date(ms).toLocaleTimeString(Qt.locale()) }
            function overrideDate() {
                Object.defineProperty(Date.prototype, "toLocaleString", {
                    get() { ++hits; return function(loc, style) { return loc.name + style } }
                })
            }
            function overrideObject() {
                const define = Object.defineProperty
                Object.defineProperty = function(obj, key, value) {
                    ++hits
                    return define(obj, key, value)
                }
            }
        }"#,
    )
    .unwrap();
    for name in ["stamp", "format", "day", "time"] {
        assert!(unit.functions.iter().find(|f| &*f.name == name).unwrap().native.is_some(), "{name}");
    }
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |m, a: &[Value]| e.invoke(&o, m, a).unwrap().unwrap().text();
        let mut out = Vec::new();
        let mut seed = 101u32;
        for n in 0..if cfg!(miri) { 2 } else { 64 } {
            step(&mut seed);
            let x = match n {
                0 => 0.,
                1 => -0.9,
                2 => f64::NAN,
                3 => 8.65e15,
                _ => f64::from(seed as i32) * 1234.567,
            };
            for m in ["stamp", "day", "time"] {
                out.push(invoke(m, &[Value::Number(x)]));
            }
        }
        invoke("overrideObject", &[]);
        out.push(invoke("day", &[0.into()]));
        invoke("overrideDate", &[]);
        out.push(invoke("stamp", &[0.into()]));
        let hits = o.num(o.ty().slot(Atom::new("hits")).unwrap());
        o.destroy();
        e.shut_down();
        (out, hits)
    };
    let reference = run(false);
    assert_eq!(reference.1, 4.);
    assert_eq!(run(true), reference);
}

#[test]
fn event_literal_templates_survive_collection_and_mutation() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            function entry(n) {
                return { path: "path" + n, startHour: n / 60, durationHours: n / 30,
                    column: 0, columns: 1, uid: n, allDay: false, hidden: false,
                    calendar: { id: n, name: "name" }, events: [{ id: n, title: "title" }, null],
                    "11": n, "2": n + 1, before: n < 0, after: n > 60, endHour: n / 20 }
            }
            function mutate(x) {
                x.calendar.name = "changed"
                x.events[0].id++
                x.events.push("added")
                delete x.path
                x.newField = 123
                Object.freeze(x)
            }
            function check(x, y) {
                return [Object.keys(y).join(","), x.events.length, y.events.length, y.events[0].id,
                    y.calendar.name, y.path, y.endHour, x !== y, x.events !== y.events].join("|")
            }
        }"#,
    )
    .unwrap();
    assert!(unit.functions.iter().find(|f| &*f.name == "entry").unwrap().native.is_some());
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap();
        let mut seed = 991u32;
        let mut results = Vec::new();
        for i in 0..if cfg!(miri) { 1 } else { 64 } {
            step(&mut seed);
            let arg = Value::Number(f64::from(seed as i32));
            let x = invoke("entry", std::slice::from_ref(&arg));
            invoke("mutate", std::slice::from_ref(&x));
            if i % 8 == 0 {
                e.js().collect_garbage();
            }
            let y = invoke("entry", &[arg]);
            results.push(invoke("check", &[x, y]).text());
        }
        o.destroy();
        e.release_unused();
        e.shut_down();
        results
    };
    let reference = run(false);
    assert!(reference[0].starts_with("2,11,path,startHour,"));
    assert!(reference[0].ends_with("|true|true"));
    assert_eq!(run(true), reference);
}

#[test]
fn optional_role_in_literal_respects_inherited_getters() {
    let unit = compile(
        URL,
        r#"import QtQml
        import QtQml.Models
        Instantiator {
            model: ListModel { ListElement { first: 3 } }
            delegate: QtObject {
                required property var model
                property int hits: 0
                function entry() { return { n: model.first, path: model.originalPath ?? "none" } }
                function install() {
                    Object.defineProperty(Object.getPrototypeOf(model), "originalPath", {
                        get() { ++hits; return "from prototype" }, configurable: true
                    })
                }
                function text(x) { return x.path + x.n }
            }
        }"#,
    )
    .unwrap();
    for native in [false, true] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let item = o.obj(o.ty().slot(Atom::new("object")).unwrap()).unwrap();
        let invoke = |name, args: &[Value]| e.invoke(&item, name, args).unwrap().unwrap();
        let entry = || invoke("text", &[invoke("entry", &[])]).text();
        assert_eq!(&*entry(), "none3");
        invoke("install", &[]);
        assert_eq!(&*entry(), "from prototype3");
        assert_eq!(item.get_named("hits").unwrap().number(), 1.);
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn a_url_reads_decoded_and_keeps_what_it_is() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property url file: "file:///tmp/a%20b%23%c3%a4"
            property string text: file
            property string joined: "<" + file + ">"
            function all() {
                return [text, joined, String(file), JSON.stringify({ file }), JSON.stringify([Qt.url("a%20b")]),
                    file == "file:///tmp/a b%23\u00e4", typeof file, JSON.stringify(Qt.resolvedUrl(""))].join("|")
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let all = e.invoke(&o, "all", &[]).unwrap().unwrap();
        let file = "file:///tmp/a b%23\u{e4}";
        let want = format!(r#"{file}|<{file}>|{file}|{{"file":"{file}"}}|["a b"]|true|object|"""#);
        assert_eq!(&*all.text(), want, "native: {native}");
        assert_eq!(&*o.string(o.ty().slot(Atom::new("file")).unwrap()), "file:///tmp/a%20b%23%c3%a4");
        o.destroy();
        e.shut_down();
    }
}

/// The clipboard keeps pictures of up to 50 MB. A text that is added to itself still has to end.
#[test]
fn a_url_holds_the_base64_of_a_large_picture() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            function length() {
                return (() => {
                    const data = "x".repeat(6 << 20)
                    let s = data + data
                    s += data
                    return ("data:image/png;base64," + s).length + `${data}${s}`.length + data.concat(s).length
                })()
            }
            function endless() {
                return (() => { let s = "x"; try { while (true) s += s } catch (e) { return e.toString() } })()
            }
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let o = e.create(URL).unwrap();
    let call = |name| e.invoke(&o, name, &[]).unwrap().unwrap().text();
    assert_eq!(&*call("length"), (22 + 11 * (6 << 20)).to_string());
    assert_eq!(&*call("endless"), "RangeError: Invalid string length");
    o.destroy();
    e.shut_down();
}

/// Without a limit it takes all memory there is.
#[test]
fn a_text_that_doubles_forever_ends_in_an_error() {
    let source = r#"import QtQml
        QtObject {
            property int runs: 0
            function endless() {
                runs += 1
                let s = "12345"
                while (true) s = s + s
            }
        }"#;
    let unit = compile(URL, source).unwrap();
    assert!(unit.functions.iter().all(|f| f.native.is_some()));
    let e = engine(unit, true);
    let o = e.create(URL).unwrap();
    let error = e.invoke(&o, "endless", &[]).unwrap().unwrap_err().to_string();
    assert!(error.contains("Native.qml:7") && error.contains("RangeError: Invalid string length"), "{error}");
    assert_eq!(o.get_named("runs").unwrap().number(), 1.);
    o.destroy();
    e.shut_down();
}

#[test]
fn linked_reads_keep_their_instance_and_follow_branches() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: outer
            property real gap: 4
            property real width: 7
            property QtObject child: QtObject {
                property bool enabled: true
                property real size: 11
                property real copy: outer.width
                property bool large: size > 8
                property real selected: enabled ? gap : size
                property real limited: Math.max(7, size)
                property real capped: Math.min(size, 11)
                property real smallest: Math.min(outer.width, outer.gap)
                property real largest: Math.max(outer.width, outer.gap)
                property bool atMost: size <= 5
                property bool below: size < 4
                property bool atLeast: size >= 3
                property real margin: enabled ? 4 : 9
                property bool hidden: enabled ? false : true
                property string title: enabled ? "on" : "off"
                property string order: ""
                onCopyChanged: order += "c"
                onLargeChanged: order += "l"
                onSelectedChanged: order += "s"
                onLimitedChanged: order += "m"
                onTitleChanged: order += "t"
            }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let mut out = Vec::new();
        let mut seed = 137u32;
        for _ in 0..if cfg!(miri) { 3 } else { 12 } {
            let o = e.create(URL).unwrap();
            let child = o.get_named("child").unwrap().as_object().unwrap();
            let set = |o: &dux_engine::Obj, key: &str, v: Value| o.set(o.ty().slot(Atom::new(key)).unwrap(), v);
            for _ in 0..if cfg!(miri) { 2 } else { 80 } {
                step(&mut seed);
                set(&child, "enabled", (seed & 1 == 0).into());
                set(&o, "gap", f64::from(seed >> 28).into());
                set(&o, "width", f64::from(seed >> 26).into());
                set(&child, "size", f64::from((seed >> 10) & 15).into());
                for key in [
                    "copy", "large", "selected", "limited", "capped", "smallest", "largest", "atMost", "below",
                    "atLeast", "margin", "hidden", "title", "order",
                ] {
                    out.push(child.get_named(key).unwrap().text());
                }
                set(&child, "order", "".into());
            }
            o.destroy();
        }
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn starting_a_binding_keeps_a_colliding_slot_pending() {
    let padding = (0..63).map(|i| format!("property int pad{i}; ")).collect::<String>();
    let unit = compile(
        URL,
        &format!(
            r#"import QtQml
        QtObject {{
            property int n: 3
            property int first: n + 1
            {padding}
            property int second: n + 2
            property int third: first * 3
            property int fourth: second * 4
        }}"#
        ),
    )
    .unwrap();
    let e = engine(unit, true);
    e.create(URL).unwrap().destroy();
    let making = e.begin(URL).unwrap();
    let obj = making.root();
    let first = obj.ty().slot(Atom::new("first")).unwrap();
    let second = obj.ty().slot(Atom::new("second")).unwrap();
    assert_eq!(second, first + 64);
    assert_eq!(obj.read(first).number(), 4.);
    assert_eq!(obj.read(second).number(), 5.);
    let root = making.finish().unwrap();
    assert_eq!(root.get_named("fourth").unwrap().number(), 20.);
    root.destroy();
    e.shut_down();
}

/// What no document and no class declares is looked for in the script engine, which nothing may have started yet.
#[test]
fn a_binding_can_ask_for_an_unknown_member_before_any_script() {
    let source = "import QtQml
        QtObject { id: root; property QtObject other: QtObject {}; property var seen: root.other.nothing === undefined }";
    let e = engine(compile(URL, source).unwrap(), true);
    let o = e.create(URL).unwrap();
    assert!(o.get_named("seen").unwrap().truthy());
    o.destroy();
    e.shut_down();
}

#[test]
fn member_reads_keep_the_same_callable_across_calls() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property int count: 0
            signal selected(int n)
            function record(n) { count += n }
            function probe() {
                const callback = root.record
                const fire = root.selected
                fire.connect(callback)
                root.selected(5)
                root.selected.disconnect(root.record)
                fire(7)
                return [callback === root.record, fire === root.selected, count].join(",")
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        assert_eq!(&*e.invoke(&o, "probe", &[]).unwrap().unwrap().text(), "true,true,5");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn invalid_iso_text_throws_in_qt_formatters() {
    let unit = compile(URL, r#"import QtQml
        QtObject {
            function test() {
                let result = []
                for (let text of ["9223372036854775807-01-01", "300000000-03-01", "2024-01-01T25:00", "2024-01-01T12:00:NaN"]) {
                    try { result.push(Qt.formatDateTime(text, "yyyy")) }
                    catch (e) { result.push(e.message === "Invalid argument passed to formatDateTime(): " + text) }
                }
                try { result.push(Qt.formatTime("12:60", "mm")) }
                catch (e) { result.push(e.message) }
                result.push(Qt.formatDateTime("2024-02-29T24:00", "yyyy-MM-dd HH:mm"))
                return result.join("|")
            }
        }"#).unwrap();
    for native in [false, true] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let r = e.invoke(&o, "test", &[]).unwrap().unwrap();
        assert_eq!(&*r.text(), "true|true|true|true|Invalid argument passed to formatTime(): 12:60|2024-03-01 00:00");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn destroy_delay_uses_qt_signed_milliseconds() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property string gone: ""
            property Component maker: Component {
                QtObject {
                    property string label
                    Component.onDestruction: root.gone += label
                }
            }
            function schedule() {
                const delays = [Infinity, -Infinity, NaN, 1e300, 2147483648, 4294967296, 0.9, -1,
                                2147483647, 4295027296, "60000", {valueOf() { return 60000 }}]
                for (let i = 0; i < delays.length; ++i) {
                    let item = maker.createObject(root, { label: String(i) })
                    item.destroy(delays[i])
                }
                return gone
            }
        }"#,
    )
    .unwrap();
    for native in [false, true] {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        assert_eq!(&*e.invoke(&o, "schedule", &[]).unwrap().unwrap().text(), "");
        e.poll();
        assert_eq!(&*o.get_named("gone").unwrap().text(), "01234567");
        o.destroy();
        e.shut_down();
    }
}

#[test]
fn locale_records_share_no_mutable_values_or_methods() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            function check() {
                const a = Qt.locale("en_US")
                const b = Qt.locale("en_US")
                const month = b.monthName
                if (month(1) !== "February" || month.call(null, 1) !== "February") return false
                const before = b.numberOptions
                a.numberOptions = before + 2
                a.weekDays[0] = 88
                a.uiLanguages[0] = "other"
                a.monthName.mark = true
                const c = Qt.locale("fr_FR")
                const d = Qt.locale("en_US")
                const x = Qt.locale()
                x.weekDays[0] = 88
                return a.monthName(1) === "February" && b.monthName(1) !== c.monthName(1) &&
                    a.monthName !== b.monthName && !d.monthName.mark && b.numberOptions === before &&
                    b.weekDays[0] !== 88 && d.uiLanguages[0] !== "other" && Qt.locale().weekDays[0] !== 88
            }
            function intercepted() {
                let calls = 0
                Object.defineProperty(Object.prototype, "amText", { set(v) { ++calls }, configurable: true })
                Qt.locale()
                Qt.locale("de_DE")
                delete Object.prototype.amText
                return calls
            }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = common::Root(e.create(URL).unwrap());
        assert!(e.invoke(&o, "check", &[]).unwrap().unwrap().truthy());
        assert_eq!(e.invoke(&o, "intercepted", &[]).unwrap().unwrap().number(), 2.);
    }
}

#[test]
fn optional_members_keep_only_the_active_edges_and_run_the_fallback_once() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property QtObject a: QtObject { property var width: 12 }
            property QtObject b: QtObject { property var width: null }
            property QtObject source: a
            property int fallback: 32
            property var result: source?.width ?? other()
            function other() { console.log("fallback"); return fallback }
            function setSource(n) { source = n === 0 ? null : n === 1 ? a : b }
        }"#,
    )
    .unwrap();
    let run = |native| {
        let e = engine(unit.clone(), native);
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let count = calls.clone();
        e.on_log(move |_, _| count.set(count.get() + 1));
        let root = common::Root(e.create(URL).unwrap());
        let slot = |o: &dux_engine::Obj, name| o.ty().slot(Atom::new(name)).unwrap();
        let rows = ["a", "b"].map(|name| root.get_named(name).unwrap().as_object().unwrap());
        let mut out = Vec::new();
        let mut state = 73u32;
        for i in 0..if cfg!(miri) { 5 } else { 180 } {
            step(&mut state);
            let row = &rows[(state >> 24) as usize % 2];
            match state % 6 {
                0 => {
                    e.invoke(&root, "setSource", &[(((state >> 12) % 3) as i32).into()]).unwrap().unwrap();
                }
                1 => root.set(slot(&root, "fallback"), i),
                _ => {
                    let value = match (state >> 8) % 5 {
                        0 => Value::Undefined,
                        1 => Value::Null,
                        2 => false.into(),
                        3 => Value::str(""),
                        _ => i.into(),
                    };
                    row.set(slot(row, "width"), value);
                }
            }
            out.push((root.get_named("result").unwrap().text().to_string(), calls.get()));
        }
        assert!(calls.get() > 0 || cfg!(miri));
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn shutdown_does_not_run_bindings_against_partly_destroyed_singletons() {
    let unit = compile(URL, "import QtQml\nimport Local\nQtObject { property bool ready: Consumer.ready }").unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        e.register_embedded(
            "Local",
            "Consumer",
            "file:///Consumer.qml",
            r#"pragma Singleton
            import QtQml
            import Local
            QtObject {
                property var transport: Producer
                readonly property bool ready: transport.connected
            }"#,
        );
        e.register_embedded(
            "Local",
            "Producer",
            "file:///Producer.qml",
            "pragma Singleton\nimport QtQml\nQtObject { property bool connected: true }",
        );
        let root = e.create(URL).unwrap();
        assert!(root.get_named("ready").unwrap().truthy());
        root.destroy();
        e.shut_down();
    }
}

#[test]
fn guarded_calls_keep_annotations_reads_and_overridden_methods() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: root
            property var counter: ({n: 0})
            function hits() { return counter.n }
            property bool visible: true
            property var data: ({get label() { ++counter.n; return "abc" }})
            property string observed: choose("text") + "!"
            function choose(name: string): string {
                if (visible) return name
                return data.label
            }
            function key(name: string): string {
                if (name.startsWith("a") && name.endsWith("c")) return name
                return "?"
            }
            function read(name) { return root.choose(name) + "-" + root.key(name) }
            function number(n: int): int { return n + 0.9 }
            function tail(n: real): int { return plus(n) }
            function plus(n) { return n + 0.7 }
            function annotated(n: bool): string { return n }
            function replace() {
                Object.defineProperty(String.prototype, "startsWith", {
                    get() { ++counter.n; return function() { ++counter.n; return true } }
                })
            }
        }"#,
    )
    .unwrap();
    for name in ["choose", "key", "read", "number", "tail", "annotated"] {
        assert!(unit.functions.iter().find(|f| &*f.name == name).unwrap().native.is_some(), "{name}");
    }
    let run = |native| {
        let e = engine(unit.clone(), native);
        let o = e.create(URL).unwrap();
        let invoke = |name, args: &[Value]| e.invoke(&o, name, args).unwrap().unwrap();
        let hits = || invoke("hits", &[]).number();
        let mut out = Vec::new();
        for name in ["abc", "a🎛c", "🎛", "", "x", "ab", "ábc"] {
            out.push(invoke("read", &[name.into()]).text());
        }
        for i in 0..if cfg!(miri) { 2 } else { 64 } {
            let n = (i * 43 % 89) as f64 - 44.;
            for v in [n.into(), (n + 0.7).into(), Value::from(n.to_string()), Value::Null, Value::Undefined] {
                for method in ["number", "tail", "annotated", "choose"] {
                    out.push(invoke(method, std::slice::from_ref(&v)).text());
                }
            }
        }
        for method in ["number", "tail", "annotated", "choose"] {
            out.push(invoke(method, &[]).text());
        }
        assert_eq!(hits(), 0.);
        o.set(o.ty().slot(Atom::new("visible")).unwrap(), false);
        assert_eq!(&*o.get_named("observed").unwrap().text(), "abc!");
        assert_eq!(hits(), 1.);
        out.push(invoke("read", &["abc".into()]).text());
        assert_eq!(hits(), 2.);
        invoke("replace", &[]);
        assert_eq!(&*invoke("key", &["xyzc".into()]).text(), "xyzc");
        assert_eq!(hits(), 4.);
        o.destroy();
        e.shut_down();
        out
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn repeated_outer_reads_use_the_current_component_and_track_every_member() {
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            id: owner
            property int left: 3
            property int right: 7
            property Component maker: Component {
                QtObject {
                    property int sum: owner.left + owner.right + owner.left
                    property int copy: owner.right
                    function between() { return owner.left + owner.bump() + owner.left }
                }
            }
            function bump() { left += 1; return 0 }
            function build() { return maker.createObject(owner) }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let a = e.create(URL).unwrap();
        let b = e.create(URL).unwrap();
        let build = |o| e.invoke(o, "build", &[]).unwrap().unwrap().as_object().unwrap();
        let x = build(&a);
        let y = build(&b);
        assert_eq!(x.get_named("sum").unwrap().number(), 13.);
        a.set(a.ty().slot(Atom::new("right")).unwrap(), 10);
        assert_eq!(x.get_named("copy").unwrap().number(), 10.);
        assert_eq!(e.invoke(&x, "between", &[]).unwrap().unwrap().number(), 7.);
        assert_eq!(x.get_named("sum").unwrap().number(), 18.);
        assert_eq!(y.get_named("sum").unwrap().number(), 13.);
        a.destroy();
        b.destroy();
        e.shut_down();
    }
}

#[test]
#[cfg(not(miri))]
fn local_date_text_uses_the_pre_transition_offset() {
    // Give the child a deterministic zone without changing other tests' clocks.
    if ran_with("local_date_text_uses_the_pre_transition_offset", &[("TZ", "EST5EDT,M3.2.0,M11.1.0")]) {
        return;
    }
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            property date spring: "2026-03-08T02:30:00"
            property date fall: "2026-11-01T01:30:00"
            function dates() { return spring.toISOString() + " " + fall.toISOString() }
        }"#,
    )
    .unwrap();
    for native in [true, false] {
        let e = engine(unit.clone(), native);
        let o = common::Root(e.create(URL).unwrap());
        assert_eq!(
            e.invoke(&o, "dates", &[]).unwrap().unwrap().text().as_ref(),
            "2026-03-08T07:30:00.000Z 2026-11-01T05:30:00.000Z"
        );
    }
}

#[test]
#[cfg(all(target_os = "linux", not(miri)))]
fn arabic_locale_does_not_mirror_the_application() {
    if ran_with("arabic_locale_does_not_mirror_the_application", &[("LC_ALL", "ar_EG.UTF-8")]) {
        return;
    }
    // Qt 6.12.1 without an application direction override.
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            function directions() { return [Qt.locale().textDirection, Qt.application.layoutDirection].join() }
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let o = common::Root(e.create(URL).unwrap());
    assert_eq!(e.invoke(&o, "directions", &[]).unwrap().unwrap().text().as_ref(), "1,0");
}

#[test]
#[cfg(not(miri))]
fn locale_case_uses_the_system_or_first_requested_language() {
    let turkish = [("LC_ALL", "tr_TR.UTF-8"), ("AppleLocale", "tr_TR")];
    if ran_with("locale_case_uses_the_system_or_first_requested_language", &turkish) {
        return;
    }
    // Qt 6.12.1, including a dot above separated from I by a mark below.
    let unit = compile(
        URL,
        r#"import QtQml
        QtObject {
            function cases() {
                const s = "Iİıi"
                return [s.toLocaleLowerCase(),s.toLocaleUpperCase(),s.toLocaleUpperCase("en"),
                        s.toLocaleLowerCase(["en","tr"]),s.toLocaleLowerCase("tr-TR"),
                        "I\u0323\u0307I\u0301\u0307".toLocaleLowerCase(),s.toUpperCase()].join()
            }
        }"#,
    )
    .unwrap();
    let e = engine(unit, true);
    let o = common::Root(e.create(URL).unwrap());
    assert_eq!(
        e.invoke(&o, "cases", &[]).unwrap().unwrap().text().as_ref(),
        "ıiıi,IİIİ,IİII,ii\u{307}ıi,ıiıi,i\u{323}ı\u{301}\u{307},IİII"
    );
}
