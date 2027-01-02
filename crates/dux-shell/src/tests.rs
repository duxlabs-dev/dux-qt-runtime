// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use std::sync::Arc;
pub(super) struct Source(pub String);
impl dux_engine::Source for Source {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
        dux_qml::compile(url, &self.0).map(Arc::new).map_err(|errors| errors.into_iter().map(Error::from).collect())
    }
}
/// A `\` of Windows would start an escape sequence.
fn in_qml(path: &std::path::Path) -> String {
    path.to_str().unwrap().replace('\\', "/")
}

pub(super) fn qml(text: &str) -> Obj {
    let o = make(text);
    reload(&o, None);
    o
}
pub(super) fn source(text: &str) -> Source {
    Source(format!("import QtQuick\nimport Quickshell\n{text}"))
}
fn make(text: &str) -> Obj {
    make_with(text, None)
}
fn make_with(text: &str, desktop: Option<LazyEntries>) -> Obj {
    let e = Engine::new(source(text));
    dux_quick::register(&e);
    register(&e);
    e.provide(Rc::new(ShellConfig {
        shell_dir: "/tmp".into(),
        env: Env::default()
            .with("TEST", "yes")
            .with("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
            .with("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/dev/null"),
        desktop,
        ..Default::default()
    }));
    e.on_warning(|e| panic!("{e}"));
    e.create("file:///tmp/Test.qml").unwrap_or_else(|es| panic!("{es:?}"))
}
#[test]
fn root() {
    let o = qml(r#"ShellRoot {
 property string answer: Quickshell.shellPath(Quickshell.env("TEST"))
 property bool ok: Quickshell.processId > 0 && Quickshell.env("MISSING") === null
 Scope { Singleton {} }
 PersistentProperties { onLoaded: Quickshell.clipboardText = "copy" }
 property string copy: Quickshell.clipboardText
 }"#);
    assert_eq!(&*o.get_named("answer").unwrap().text(), "/tmp/yes");
    assert!(o.get_named("ok").unwrap().truthy());
    assert_eq!(&*o.get_named("copy").unwrap().text(), "copy");
}
#[test]
fn a_busy_ring_rests_until_its_window_is_opened() {
    let e = Engine::new(source(
        "import QtQuick.Controls.Basic
        FloatingWindow { visible: false; BusyIndicator {} }",
    ));
    dux_quick::register(&e);
    dux_controls::register(&e);
    register(&e);
    let o = e.create("file:///tmp/Test.qml").unwrap_or_else(|es| panic!("{es:?}"));
    reload(&o, None);
    let moves = || dux_quick::clock::active(&e);
    assert!(!moves());
    let visible = o.ty().slot(dux_engine::Atom::new("visible")).unwrap();
    o.write(visible, true.into()).unwrap();
    assert!(moves());
    o.write(visible, false.into()).unwrap();
    assert!(!moves());
    o.destroy();
    e.shut_down();
}
#[test]
fn written_size_is_the_implicit_one() {
    let o = make(
        "FloatingWindow { implicitWidth: 400; property string sizes: [width, height, implicitWidth, implicitHeight].join() }",
    );
    let warned = warnings(&o);
    let number = |n: f64| dux_engine::Value::from(n);
    let slot = |n: &str| o.ty().slot(dux_engine::Atom::new(n)).unwrap();
    o.assign(slot("width"), number(300.)).unwrap();
    o.assign(slot("height"), number(200.)).unwrap();
    assert_eq!(&*o.get_named("sizes").unwrap().text(), "300,200,300,200");
    assert!(warned.borrow()[0].ends_with("Setting `width` is deprecated. Set `implicitWidth` instead."));
    assert_eq!(warned.borrow().len(), 2);
}
#[test]
#[ignore = "waits for two real minute boundaries"]
fn minute_clock_sleeps_between_ticks() {
    use std::time::{Duration, Instant};
    let o = qml("SystemClock { precision: SystemClock.Minutes }");
    let e = o.engine();
    e.poll();
    let (tx, rx) = std::sync::mpsc::channel();
    e.set_waker(Arc::new(move || tx.send(()).unwrap()));
    e.on_wake(|| panic!("unexpected local wake"));
    for i in 0..2 {
        let before = o.get_named("minutes").unwrap();
        let wait = e.event_deadline().unwrap().saturating_duration_since(Instant::now());
        if i == 1 {
            assert!(wait > Duration::from_secs(59), "early deadline {wait:?}");
        }
        assert!(wait <= Duration::from_secs(60));
        assert_eq!(rx.recv_timeout(wait), Err(std::sync::mpsc::RecvTimeoutError::Timeout));
        e.poll();
        assert_ne!(before.text(), o.get_named("minutes").unwrap().text());
    }
}
#[test]
fn clocks() {
    let o = qml(
        "Scope { SystemClock { id: c; precision: SystemClock.Hours } ElapsedTimer { id: t } property bool ok: c.seconds === 0 && c.minutes === 0 && t.elapsedNs() >= 0 }",
    );
    assert!(o.get_named("ok").unwrap().truthy());
}
#[test]
fn wake() {
    let e = Engine::new(Source(String::new()));
    let (tx, rx) = std::sync::mpsc::channel();
    e.set_waker(Arc::new(move || tx.send(()).unwrap()));
    let wake = e.waker();
    std::thread::spawn(move || wake()).join().unwrap();
    rx.try_recv().unwrap();
}
#[test]
fn models() {
    let o = qml(r#"Scope {
 ScriptModel { id: model; values: ["x","y"]; comparisonMode: ObjectComparison.Identity }
 Variants { id: v; model: ["a","b"]; QtObject { required property string modelData } }
 ObjectRepeater { id: r; model: 3; QtObject { required property int index } }
 LazyLoader { id: l; active: true; QtObject { property int answer: 42 } }
 property bool ok: v.instances.length === 2 && v.instances[1].modelData === "b" && r.count === 3 && l.active && l.item.answer === 42
 }"#);
    assert!(o.get_named("ok").unwrap().truthy());
    assert_eq!(o.owned_children().iter().find_map(|c| c.as_model().map(|m| m.count())), Some(2));
}
#[test]
fn a_removed_row_is_named_by_where_it_was() {
    let o = qml(r#"ObjectRepeater {
 property string removed: ""
 function show(rows) { model = rows }
 model: ["a","b","c"]
 onObjectRemoved: (index, object) => removed += index + object.modelData
 QtObject { required property string modelData }
 }"#);
    for rows in [["a", "b"].as_slice(), &["b"]] {
        let rows: Vec<Value> = rows.iter().map(|row| Value::str(*row)).collect();
        o.engine().invoke(&o, "show", &[rows.into()]).unwrap().unwrap();
    }
    assert_eq!(&*o.get_named("removed").unwrap().text(), "2c0a");
}
#[cfg(unix)]
#[test]
fn directories_of_pam_are_paths() {
    let e = Engine::new(Source(
        r#"import QtQuick
import Quickshell.Services.Pam
QtObject {
 property PamContext near: PamContext { configDirectory: "pam%20d" }
 property PamContext far: PamContext { configDirectory: "/x/a%20b?c" }
 property string all: near.configDirectory + "|" + far.configDirectory
}"#
        .into(),
    ));
    dux_quick::register(&e);
    register(&e);
    let o = e.create("file:///tmp/my%23shell/Test.qml").unwrap();
    // Recorded with dux-qt-runtime.
    assert_eq!(&*o.get_named("all").unwrap().text(), "/tmp/my#shell/pam d|/x/a b");
}
#[test]
fn negative_numbers_are_not_the_first() {
    let o = qml(r#"import Quickshell.Io
Scope {
 ObjectRepeater { id: r; model: 1; QtObject {} }
 property string all: [r.objectAt(0) === null, r.objectAt(-1), FileViewError.toString(-1),
                       QsMenuButtonType.toString(-1), QsMenuButtonType.toString(7)].join()
 }"#);
    // The names were recorded with dux-qt-runtime.
    let all = "false,,Invalid error,Invalid button type,Invalid button type";
    assert_eq!(&*o.get_named("all").unwrap().text(), all);
}
#[test]
fn geometry() {
    let o = qml(
        "Scope { Region { id: mask; shape: RegionShape.Ellipse; Region { intersection: Intersection.Subtract } } Item { id: i; x: 10; width: 3; property real pos: QsWindow.itemRect(i).x } TransformWatcher { a: i } ColorQuantizer { id: q; imageRect: Qt.rect(1.6, 2.4, 10.5, 20.5) } QsMenuAnchor { id: m; anchor.edges: Edges.Top } QsMenuOpener { id: op } property bool ok: i.pos === 10 && q.imageRect === Qt.rect(2, 2, 11, 21) && mask.regions.length === 1 && m.anchor.edges === 1 && op.children.values.length === 0 }",
    );
    assert!(o.get_named("ok").unwrap().truthy());
}
#[test]
fn a_corner_set_to_nothing_changes_a_round_region() {
    let o = qml(r#"Region {
 property int changes: 0
 function square() { changes = 0; topLeftRadius = 0; topLeftRadius = 0 }
 width: 40; height: 30; radius: 10
 onChanged: changes++
 }"#);
    let round = region::rectangles(&o);
    o.engine().invoke(&o, "square", &[]).unwrap().unwrap();
    assert_eq!(o.get_named("changes").unwrap().number(), 1.);
    assert_ne!(region::rectangles(&o), round);
}
#[test]
fn empty_desktop() {
    let o = qml(
        "Scope { property bool ok: DesktopEntries.applications.values.length === 0 && DesktopEntries.byId('missing') === null }",
    );
    assert!(o.get_named("ok").unwrap().truthy());
}
#[test]
fn desktop_entries_are_there_when_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("applications");
    std::fs::create_dir(&apps).unwrap();
    let write = |id: &str, name: &str| {
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={name}\nActions=New;\n\n[Desktop Action New]\nName=New\nExec=/bin/true\n"
        );
        std::fs::write(apps.join(format!("{id}.desktop")), text).unwrap()
    };
    (0..50).for_each(|i| write(&format!("app{i:02}"), &format!("App {i}")));
    let root = dir.path().to_str().unwrap().to_owned();
    let make = |text: &str| {
        let env = Env::default().with("XDG_DATA_HOME", &root).with("XDG_DATA_DIRS", &root);
        let start = move || {
            RefCell::new(dux_services::desktop::DesktopEntries::start(
                &env,
                &Default::default(),
                dux_services::service::noop_waker(),
            ))
        };
        let o = make_with(text, Some(Rc::new(std::cell::LazyCell::new(Box::new(start)))));
        reload(&o, None);
        o
    };
    let changes = r#"
        property int changes: 0
        Connections { target: DesktopEntries; function onApplicationsChanged() { changes++ } }"#;
    let model = make(&format!(
        r#"Scope {{ {changes}
        property var model: DesktopEntries.applications
        property var unchanged: model.values[0]
        property var changed: DesktopEntries.byId("app07")
        property string all: DesktopEntries.applications.values.map(a => a.name).join()
        property string first
        Component.onCompleted: first = all
        }}"#
    ));
    let asked = make(&format!(
        r#"Scope {{ {changes}
        readonly property var app: DesktopEntries.byId("APP07")
        readonly property string name: app.name
        property bool stable
        Component.onCompleted: {{
            const action = app.actions[0]
            const again = DesktopEntries.heuristicLookup("app07")
            stable = app === again && action.name === "New" && action === again.actions[0]
        }}
        }}"#
    ));
    let text = |o: &Obj, name: &str| o.get_named(name).unwrap().text().to_string();
    // Recorded with dux-qt-runtime on Qt 6.12.1 after the applications list arrived.
    assert!(asked.get_named("stable").unwrap().truthy());
    let all = (0..50).map(|i| format!("App {i}")).collect::<Vec<_>>().join(",");
    assert_eq!((text(&model, "first"), text(&asked, "name")), (all, "App 7".to_owned()));
    for o in [&model, &asked] {
        (0..3).for_each(|_| o.engine().poll());
        assert_eq!(o.get_named("changes").unwrap().number(), 0.);
    }

    let entry = |name| model.get_named(name).unwrap().as_object().unwrap();
    let unchanged = entry("unchanged");
    let changed = entry("changed");
    let first_action = |app: &Obj| values(app, &app.get_named("actions").unwrap())[0].as_object().unwrap();
    let kept = first_action(&unchanged);
    let replaced = first_action(&changed);
    write("app07", "Other");
    write("app50", "New");
    until(&asked, || text(&asked, "name") == "Other");
    until(&model, || text(&model, "all").ends_with(",New"));
    assert!(text(&model, "all").contains(",Other,"));
    model.engine().poll();
    assert!(first_action(&unchanged) == kept);
    assert!(replaced.is_destroyed());
    assert_eq!(changed.owned_children().len(), 1);
    assert!(model.get_named("changes").unwrap().number() > 0.);

    // Who only listens is told once they were read.
    let listens = make(&format!("Scope {{ {changes} }}"));
    until(&listens, || listens.get_named("changes").unwrap().number() == 1.);
}
fn warnings(o: &Obj) -> Rc<RefCell<Vec<String>>> {
    let all = Rc::new(RefCell::new(Vec::new()));
    let to = all.clone();
    o.engine().on_warning(move |e| to.borrow_mut().push(e.message.clone()));
    all
}
fn until(o: &Obj, condition: impl Fn() -> bool) {
    let start = std::time::Instant::now();
    while !condition() {
        assert!(start.elapsed().as_secs() < 5);
        o.engine().poll();
        std::thread::sleep(std::time::Duration::from_millis(4))
    }
}
#[test]
fn files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        r#"{"name":"ok","nested":{"count":5},"items":["x","y"],"other":{"a":4},"fixed":9,"rows":[{}]}"#,
    )
    .unwrap();
    let o=qml(&r#"import Quickshell.Io
 FileView {
 path: "PATH"; blockLoading: true; blockWrites: true; watchChanges: true
 property int runs: 0
 property int changes: 0
 property int edits: 0
 onLoaded: runs++
 onFileChanged: changes++
 onAdapterUpdated: edits++
 JsonAdapter {
 property string name
 property JsonObject nested: JsonObject { property int count }
 property list<string> items
 property var other
 readonly property int fixed: 2
 readonly property list<JsonObject> rows: []
 }
 property bool ok: loaded && adapter.fixed === 2 && adapter.rows.length === 1 && adapter.name === "ok" && adapter.items.length === 2 && adapter.nested.count === 5 && adapter.other.a === 4
 function save() { adapter.nested.count = 7; return writeAdapter() }
 }"#.replace("PATH", &in_qml(&path)));
    until(&o, || o.get_named("runs").unwrap().number() > 0.);
    assert!(o.get_named("ok").unwrap().truthy());
    assert_eq!(o.get_named("edits").unwrap().number(), 0.);
    assert!(o.engine().invoke(&o, "save", &[]).unwrap().unwrap().truthy());
    assert_eq!(o.get_named("edits").unwrap().number(), 1.);
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(v["nested"]["count"], 7);
    until(&o, || o.get_named("changes").unwrap().number() > 0.);

    // What is written reaches the adapter too, in the order that Quickshell has on Qt 6.12. There `waiting` ends with 7.
    let o = qml(&r#"import QtQuick
import Quickshell.Io
FileView {
    path: "DIR/new"; blockWrites: true; printErrors: false
    property string log
    function say(what) { log += what + a.n + " " }
    onDataChanged: say("data")
    onTextChanged: say("text")
    onSaved: say("saved")
    onSaveFailed: code => say("failed" + code + ":")
    onLoaded: say("loaded")
    JsonAdapter { id: a; property int n: 1 }
    property JsonAdapter shapes: JsonAdapter {
        property var none: []; property var nothing: ({}); property var list: [1, [2.5], { k: "a\"/\u00e9" }]
        property real small: 1e-7; property date day: new Date(2001, 1, 3, 4, 5, 6, 7); property var days: [day]
    }
    function shaped() { adapter = shapes; writeAdapter(); return text() }
    function took() { const all = log; log = ""; return all }
    function digit() { return text().match(/\d/)[0] }
    function run() {
        waitForJob()
        const all = [(took(), setText('{"n": 5}'), took())]
        a.n = 6; reload(); waitForJob(); all.push("again", took())
        blockWrites = false
        setText('{"n": 7}'); all.push("later", took()); waitForJob(); all.push(took())
        writeAdapter(); a.n = 8; waitForJob(); all.push("waiting", took())
        blockWrites = true
        path = "DIR/settings.json/none"; waitForJob(); took()
        setText('{"n": 9}'); all.push("failing", took())
        blockWrites = false
        path = "DIR/first"
        all.push("two", setText('{"n": 1}'), setText('{"n": 2}'), setText('{"n": 2}'), took())
        path = "DIR/new"; all.push(took(), "old", loaded, digit()); waitForJob(); all.push("new", digit(), took())
        blockWrites = true
        return all.join(" ").replace(/ +/g, " ")
    }
}"#
    .replace("DIR", &in_qml(dir.path())));
    assert_eq!(
        &*o.engine().invoke(&o, "run", &[]).unwrap().unwrap().text(),
        "data1 text5 saved5 again loaded6 later data6 text7 saved7 waiting data8 text8 saved8 failing data8 text9 \
         failed3:9 two true true false data9 text1 saved1 data1 text2 saved2 old true 2 new 7 data2 text7 loaded7 "
    );
    o.set(o.ty().slot(dux_engine::Atom::new("path")).unwrap(), Value::str(in_qml(&dir.path().join("shapes"))));
    assert_eq!(
        &*o.engine().invoke(&o, "shaped", &[]).unwrap().unwrap().text(),
        r#"{
    "day": "2001-02-03T04:05:06.007",
    "days": [
        "2001-02-03T04:05:06.007"
    ],
    "list": [
        1,
        [
            2.5
        ],
        {
            "k": "a\"/é"
        }
    ],
    "none": [
    ],
    "nothing": {
    },
    "small": 1e-07
}
"#
    );
}
/// None of these may leave an old value, which the next save would write.
#[test]
fn an_adapter_keeps_up_with_what_is_written_and_read() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("both", "{}"),
        ("again", r#"{"n": 7}"#),
        ("nested", "{}"),
        ("same", "{}"),
        ("early", r#"{"n": 7}"#),
        ("other", "old"),
        ("b", r#"{"m": 2}"#),
    ] {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    std::fs::write(dir.path().join("a"), "\u{feff}{\"n\": 1, \"m\": 1}").unwrap();
    let o = qml(&r#"import QtQuick
import Quickshell.Io
Item {
    component Two: JsonAdapter { property int n; property int m }
    // An adapter that is written after a text was.
    FileView { id: both; path: "DIR/both"; Two { id: first } }
    // The same text is read again before the adapter has it.
    FileView {
        id: again
        property bool once: true
        property int told
        onDataChanged: if (once) { once = false; reload(); waitForJob() }
        onTextChanged: told++
        Two { id: second }
    }
    // Another text is written while the adapter takes one over.
    FileView {
        id: nested; path: "DIR/nested"; blockWrites: true
        Two { id: third; onMChanged: if (m === 1) nested.setText('{"n": 2, "m": 2}') }
    }
    // The adapter writes what a text has.
    FileView { id: same; path: "DIR/same"; Two { id: sixth } }
    // The adapter is written before it has what was read.
    FileView { id: early; path: "DIR/early"; onDataChanged: writeAdapter(); Two { id: seventh } }
    // The same text is written to another file.
    FileView {
        id: copied; path: "DIR/first"; preload: false
        onSaved: if (path === "DIR/other") setText("copy")
    }
    FileView { id: swapped; path: "DIR/a"; Two { id: fourth } }
    Two { id: fifth }
    function run() {
        both.waitForJob()
        both.setText('{"n": 1}'); first.n = 2; both.writeAdapter(); both.waitForJob()
        again.path = "DIR/again"; again.waitForJob()
        same.waitForJob(); same.setText('{\n    "m": 0,\n    "n": 2\n}\n'); sixth.n = 2; same.writeAdapter(); sixth.n = 3; same.waitForJob()
        nested.waitForJob(); nested.setText('{"n": 1, "m": 1}')
        early.waitForJob(); early.waitForJob()
        copied.setText("copy"); copied.path = "DIR/other"; copied.waitForJob()
        swapped.waitForJob(); const old = fourth.n
        swapped.path = "DIR/b"; swapped.adapter = fifth; swapped.waitForJob()
        return [first.n, second.n, again.told, third.n, third.m, old, fifth.n, fifth.m, sixth.n, seventh.n].join()
    }
}"#
    .replace("DIR", &in_qml(dir.path())));
    assert_eq!(&*o.engine().invoke(&o, "run", &[]).unwrap().unwrap().text(), "2,7,1,2,2,1,0,2,3,7");
    assert_eq!(std::fs::read(dir.path().join("other")).unwrap(), b"copy");
}
/// The counts are those of Quickshell on Qt 6.12.
#[test]
fn adapter_updates_follow_the_objects_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    let o = qml(&r#"import QtQuick
import Quickshell.Io
FileView {
    id: view
    path: "PATH"; blockLoading: true; blockWrites: true
    property int updates: 0
    property string log: ""
    onAdapterUpdated: updates++
    component Rec: JsonObject { property int x; property JsonObject deep; property var any; property list<JsonObject> more }
    property Component rec: Component { Rec {} }
    JsonAdapter {
        id: a
        property int p
        property var any
        property JsonObject o: Rec {}
        property JsonObject twin
        property list<JsonObject> l: [Rec {}, Rec {}]
    }
    function step(name, f) { updates = 0; f(); log += name + updates + " " }
    function run() {
        const [r, s, t, u, v, w] = [1, 2, 3, 4, 5, 6].map(x => rec.createObject(view, { x }))
        const first = a.o
        step("plain", () => a.p = 5)
        step("same", () => a.p = 5)
        step("nested", () => a.o.x = 5)
        step("put", () => a.o.deep = r)
        step("within", () => r.x++)
        step("null", () => a.o.deep = null)
        step("back", () => a.o.deep = r)
        step("within", () => r.x++)
        step("var", () => a.any = s)
        step("within", () => s.x++)
        step("plain", () => a.any = 4)
        step("object", () => a.any = s)
        step("within", () => s.x++)
        step("twin", () => a.twin = a.o)
        step("within", () => a.twin.x++)
        step("one", () => a.twin = null)
        step("within", () => a.o.x++)
        step("cycle", () => { u.deep = v; v.deep = u; a.twin = u })
        step("within", () => { u.x++; v.x++ })
        step("push", () => a.l.push(w))
        step("within", () => w.x++)
        step("at", () => a.l[0] = t)
        step("within", () => t.x++)
        step("list", () => a.l = [r, s])
        step("within", () => { r.x++; s.x++ })
        step("replaced", () => a.o = t)
        step("within", () => t.x++)
        step("old", () => first.x++)
    }
}"#
    .replace("PATH", &in_qml(&path)));
    until(&o, || o.get_named("loaded").unwrap().truthy());
    o.engine().invoke(&o, "run", &[]).unwrap().unwrap();
    assert_eq!(
        o.get_named("log").unwrap().text().trim(),
        "plain1 same0 nested1 put1 within1 null1 back1 within1 var1 within1 plain1 object1 within1 twin1 within1 one1 \
         within1 cycle1 within2 push1 within1 at1 within1 list1 within2 replaced1 within1 old1"
    );
}
/// As in Quickshell on Qt 6.12, but for one signal where that has one per item that comes or goes.
#[test]
fn lists_that_a_load_filled_are_heard() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let write = |text: &str| std::fs::write(&path, text).unwrap();
    write(r#"{"l":[{"x":1},{"x":2}]}"#);
    let o = qml(&r#"import QtQuick
import Quickshell.Io
FileView {
    id: view
    path: "PATH"; blockLoading: true; blockWrites: true
    property int updates: 0
    property int changes: 0
    property bool writes: false
    property string log: ""
    onAdapterUpdated: { updates++; if (writes) writeAdapter() }
    component Rec: JsonObject { property int x }
    property Component rec: Component { Rec {} }
    JsonAdapter { id: a; property list<Rec> l; property int p; onLChanged: view.changes++ }
    function step(name, f) {
        updates = changes = 0
        f()
        log += name + changes + updates + " "
    }
    function load() {
        step("load", () => { reload(); waitForJob() })
        return a.l.map(o => o.x).join()
    }
    function change() {
        log = ""
        const [r, q] = [rec.createObject(view), rec.createObject(view)]
        step("made", () => a.l[1].x++)
        step("put", () => a.l[0] = r)
        step("within", () => r.x++)
        step("push", () => a.l.push(q))
        step("within", () => q.x++)
        step("plain", () => a.p++)
        writes = true
        step("within", () => r.x = 50)
        writes = false
        return log
    }
}"#
    .replace("PATH", &in_qml(&path)));
    until(&o, || o.get_named("loaded").unwrap().truthy());
    let call = |name: &str| o.engine().invoke(&o, name, &[]).unwrap().unwrap().text().to_string();
    let load = |text: &str| {
        write(text);
        o.set(o.ty().slot(dux_engine::Atom::new("log")).unwrap(), "");
        let items = call("load");
        format!("{}{items}", o.get_named("log").unwrap().text())
    };
    // First with what the first load made, then with what a later one took over.
    for _ in 0..2 {
        assert_eq!(call("change"), "made01 put11 within01 push11 within01 plain01 within01 ");
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["l"][0]["x"], 50);
        assert_eq!(load(r#"{"l":[{"x":1},{"x":2},{"x":3}]}"#), "load00 1,2,3");
        assert_eq!(load(r#"{"l":[{"x":7},{"x":8},{"x":9},{"x":10}]}"#), "load10 7,8,9,10");
        assert_eq!(load(r#"{"l":[]}"#), "load10 ");
        assert_eq!(load(r#"{"l":[]}"#), "load00 ");
        assert_eq!(load(r#"{"l":[{"x":1},{"x":2}]}"#), "load10 1,2");
        assert_eq!(load(r#"{"l":[{"x":3},{"x":4}]}"#), "load00 3,4");
    }
}
/// As in Quickshell on Qt 6.12, where a script that still has one finds null in its place.
#[test]
fn a_shorter_list_ends_the_objects_that_a_load_made_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, r#"{"l":[{"x":1},{"x":2,"deep":{}},{"x":4},{"x":5}],"own":[],"kept":{"x":3}}"#).unwrap();
    let o = qml(&r#"import QtQuick
import Quickshell.Io
FileView {
    id: view
    path: "PATH"; blockLoading: true; blockWrites: true
    property var gone
    property var last
    property var own
    property string ended: ""
    property int updates: 0
    onAdapterUpdated: updates++
    component Rec: JsonObject {
        property int x
        property JsonObject deep
        Component.onDestruction: { view.ended += x; a.ends++; view.reload(); view.waitForJob() }
    }
    JsonAdapter {
        id: a
        property list<Rec> l
        property list<Rec> own: [Rec { x: 7 }]
        property Rec kept
        property Rec moved
        property int ends
        onLChanged: if (view.last) moved = view.last
    }
    Component.onCompleted: own = a.own[0]
    function drop() { a.moved = null }
    function load() {
        gone = a.l[1]; last = a.l[2]; updates = 0
        reload(); waitForJob()
        return [gone, own.x, a.l.map(o => o.x), a.kept?.x, a.moved?.x, ended, updates].join()
    }
}"#
    .replace("PATH", &in_qml(&path)));
    until(&o, || o.get_named("loaded").unwrap().truthy());
    // Of the wrong type for `kept`.
    o.engine().on_warning(|_| {});
    std::fs::write(&path, r#"{"l":[{"x":1}],"kept":42}"#).unwrap();
    // An update for each that ended, whose handler changed something and loaded the same again.
    let loaded = o.engine().invoke(&o, "load", &[]).unwrap().unwrap();
    assert_eq!(loaded.text().as_ref(), ",7,1,3,4,52,2");
    // One that a script took out ends with the next load, which is one of another file.
    std::fs::write(&path, r#"{"l":[{"x":1}],"kept":43}"#).unwrap();
    o.engine().invoke(&o, "drop", &[]).unwrap().unwrap();
    let loaded = o.engine().invoke(&o, "load", &[]).unwrap().unwrap();
    assert_eq!(loaded.text().as_ref(), ",7,1,3,,524,1");
}
#[test]
fn shared_directory_watch_survives_one_view_leaving() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b");
    std::fs::write(&path, "old").unwrap();
    let o = qml(&r#"import Quickshell.Io
Scope {
    property int changes: 0
    FileView { id: a; path: "DIR/a"; watchChanges: true; preload: false }
    FileView { path: "DIR/b"; watchChanges: true; preload: false; onFileChanged: changes++ }
    Component.onCompleted: a.watchChanges = false
}"#
    .replace("DIR", &in_qml(dir.path())));
    drop(file::atomic_write(&path, b"replacement").unwrap());
    until(&o, || o.get_named("changes").unwrap().number() > 0.);
}

#[test]
fn queued_file_writes_precede_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence");
    let o = qml(&r#"import Quickshell.Io
 FileView {
    path: "PATH"
    preload: false
    blockAllReads: true
    function roundTrip() {
        for (let i = 0; i < 16; ++i) setText("value" + i)
        reload()
        return text()
    }
 }"#
    .replace("PATH", &in_qml(&path)));
    assert_eq!(&*o.engine().invoke(&o, "roundTrip", &[]).unwrap().unwrap().text(), "value15");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "value15");
}

#[test]
fn file_data_is_an_array_buffer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bytes");
    std::fs::write(&path, [0, 0xff, 42]).unwrap();
    let o = qml(&r#"import Quickshell.Io
 FileView {
    path: "PATH"
    blockLoading: true
    blockWrites: true
    function roundTrip() {
        const buffer = data()
        const view = new Uint8Array(buffer)
        view[0] = 23
        setData(buffer)
        return [typeof buffer.length, buffer.byteLength, view[1]].join(",")
    }
 }"#
    .replace("PATH", &in_qml(&path)));
    assert_eq!(&*o.engine().invoke(&o, "roundTrip", &[]).unwrap().unwrap().text(), "undefined,3,255");
    assert_eq!(std::fs::read(path).unwrap(), [23, 255, 42]);
}

#[test]
fn blocking_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("input");
    std::fs::write(&path, b"hello").unwrap();
    let o = qml(&r#"import Quickshell.Io
 FileView { path: "PATH"; preload: false; blockLoading: true; property string result: text() }"#
        .replace("PATH", &in_qml(&path)));
    assert_eq!(&*o.get_named("result").unwrap().text(), "hello");
}
#[test]
fn file_view_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bytes");
    // Not all of it is text.
    std::fs::write(&path, [104, 0xff, 0, 0xc3, 0xa9]).unwrap();
    let o = make(
        &r#"import Quickshell.Io
FileView { path: "PATH"; blockLoading: true; property string result: Array.from(new Uint8Array(data())).join() }"#
            .replace("PATH", &in_qml(&path)),
    );
    assert_eq!(&*o.get_named("result").unwrap().text(), "104,255,0,195,169");
}
#[test]
fn urls_of_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a b#.png");
    let red = dux_scene::Pixels { width: 1, height: 1, rgba: vec![255, 0, 0, 255].into() };
    dux_quick::grab::save_pixels(&red, path.to_str().unwrap()).unwrap();
    let slash = if cfg!(windows) { "/" } else { "" };
    let as_it_is = format!("file://{slash}{}", in_qml(&path));
    let text = r#"import Quickshell.Io
        Scope {
            property var colors: ColorQuantizer { source: "ESCAPED" }
            property int bytes: view.data().byteLength
            FileView { id: view; path: "URL"; blockLoading: true }
        }"#;
    let o = qml(&text.replace("ESCAPED", &as_it_is.replace(' ', "%20").replace('#', "%23")).replace("URL", &as_it_is));
    assert_eq!(o.get_named("bytes").unwrap().number(), std::fs::metadata(&path).unwrap().len() as f64);
    let colors = o.get_named("colors").unwrap().as_object().unwrap();
    until(&o, || matches!(colors.get_named("colors"), Some(Value::Array(c)) if c.len() == 1));
}
#[test]
fn quantize_extensionless_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cover");
    image::save_buffer_with_format(&path, &[255, 0, 0], 1, 1, image::ColorType::Rgb8, image::ImageFormat::Png).unwrap();
    let o = qml(&format!(r#"ColorQuantizer {{ source: "{}" }}"#, in_qml(&path)));
    until(&o, || matches!(o.get_named("colors"), Some(Value::Array(c)) if c.len() == 1));
}
#[test]
fn quantize_missing_image() {
    let o = make(r#"ColorQuantizer { source: "file:///no/such.png" }"#);
    let warned = warnings(&o);
    reload(&o, None);
    until(&o, || !warned.borrow().is_empty());
    let warned = warned.borrow();
    assert!(warned.last().unwrap().ends_with(r#"Failed to load image from "file:///no/such.png""#), "{warned:?}");
}
#[cfg(unix)]
#[test]
fn process_missing_command() {
    let o = make(
        r#"import Quickshell.Io
 Process { command: ["/missing-dux-command", "argument with space"]; running: true }"#,
    );
    let warned = warnings(&o);
    reload(&o, None);
    until(&o, || !o.get_named("running").unwrap().truthy());
    assert_eq!(
        warned.borrow().last().unwrap(),
        r#"Process failed to start, likely because the binary could not be found. Command: QList("/missing-dux-command", "argument with space")"#
    );
}
#[cfg(unix)]
#[test]
fn process_io() {
    let o = qml(r#"import Quickshell.Io
 Process {
 property int code: -1
 property string lines: ""
 command: ["/bin/sh", "-c", "read line; printf '%s:%s:%s' \"$TEST\" \"$line\" \"${HOME-absent}\"; printf 'one::two' >&2; exit 4"]
 stdinEnabled: true
 running: true
 onStarted: write("hello\n")
 stdout: StdioCollector {}
 stderr: SplitParser { splitMarker: "::"; onRead: data => lines += "[" + data + "]" }
 onExited: c => code = c
 property string output: stdout.text
 }"#);
    until(&o, || o.get_named("code").unwrap().number() == 4.);
    assert_eq!(&*o.get_named("output").unwrap().text(), "yes:hello:absent");
    assert_eq!(&*o.get_named("lines").unwrap().text(), "[one][two]");
}
#[cfg(unix)]
const SLOW_READER: &str = r#"import QtQuick
import Quickshell.Io
Process {
    id: process
    property int count: 0
    property string log: ""
    function slowly(line) {
        count++
        log += line + " "
        for (const start = Date.now(); Date.now() < start + 3;) {}
    }
    running: true
    stdout: SplitParser { onRead: line => process.slowly(line) }
    stderr: SplitParser { onRead: line => process.slowly("e" + line) }
    onExited: code => log += "exited" + code + " "
"#;
#[cfg(unix)]
fn numbers(prefix: &str, n: usize) -> String {
    (1..=n).map(|i| format!("{prefix}{i} ")).collect()
}
#[cfg(unix)]
#[test]
fn a_program_that_writes_a_lot_leaves_time_for_the_rest() {
    let o = qml(&format!(
        r#"{SLOW_READER}
    command: ["sh", "-c", "seq 1 60; seq 1 20 >&2; printf tail; exit 3"]
}}"#
    ));
    let count = || o.get_named("count").unwrap().number();
    let log = || o.get_named("log").unwrap().text().to_string();
    let most = Cell::new(0f64);
    let before = Cell::new(0.);
    until(&o, || {
        most.set(most.get().max(count() - before.replace(count())));
        log().contains("exited")
    });
    // Each takes 3 of the 4 ms that there are in a turn of the loop.
    assert!(most.get() <= 3., "{} at once", most.get());
    let log = log();
    let (out, err): (Vec<_>, Vec<_>) =
        log.split_inclusive(' ').partition(|l| !l.starts_with('e') || l.starts_with("ex"));
    // The end of a stream without a marker comes last.
    assert_eq!(out.concat(), numbers("", 60) + "tail exited3 ");
    assert_eq!(err.concat(), numbers("e", 20));
}
#[cfg(unix)]
#[test]
fn a_process_starts_again_after_the_output_that_waits() {
    let o = qml(&format!(
        r#"{SLOW_READER}
    command: ["seq", "1", "20"]
    onCountChanged: if (count === 5) {{ running = false; running = true }}
}}"#
    ));
    let log = || o.get_named("log").unwrap().text().to_string();
    until(&o, || log().matches("exited").count() == 2);
    let once = numbers("", 20) + "exited0 ";
    assert_eq!(log(), once.repeat(2));
}
/// Until all that a program wrote is there and its end is known, which its process hears in one turn of the loop then.
#[cfg(unix)]
fn let_it_end(process: &Obj) {
    let pid = rustix::process::Pid::from_raw(process.get_named("processId").unwrap().number() as i32).unwrap();
    while rustix::process::test_kill_process(pid).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}
#[cfg(unix)]
#[test]
fn lines_do_not_depend_on_the_size_of_the_output() {
    let read = |script: &str, marker: &str, handler: &str| {
        let o = qml(&format!(
            r#"import QtQuick
import Quickshell.Io
Process {{
    id: process
    property string log: ""
    property bool done: false
    command: ["sh", "-c", "x() {{ head -c $1 /dev/zero | tr '\\0' x; }}; {script}"]
    running: true
    stdout: SplitParser {{
        id: parser
        splitMarker: "{marker}"
        onRead: line => {{ process.log += line.replace(/x+/, x => x.length) + "|"; {handler} }}
    }}
    onExited: done = true
}}"#
        ));
        let_it_end(&o);
        until(&o, || o.get_named("done").unwrap().truthy());
        o.get_named("log").unwrap().text().to_string()
    };
    // As Quickshell reads them, which doesn't see a marker right behind another.
    for size in [10, 65_534, 65_535, 65_536] {
        assert_eq!(read(&format!("x {size}; printf '\\\\n\\\\nb\\\\n'"), "\\n", ""), format!("{size}|\nb|"));
        assert_eq!(read(&format!("x {size}; printf ::::b::"), "::", ""), format!("{size}|::b|"));
    }
    // A handler changes the marker for what is read later.
    let script = "printf a:; x 65534; printf 'é:b:c'";
    assert_eq!(read(script, ":", r#"if (line === "a") parser.splitMarker = """#), "a|65534é|b|c|");
}
#[cfg(unix)]
#[test]
fn a_replaced_parser_reads_all_of_its_lines_and_the_next_one_none() {
    let o = qml(&format!(
        r#"{SLOW_READER}
    command: ["sh", "-c", "seq 1 20; printf rest"]
    property var other: SplitParser {{ onRead: line => process.log += "other " + line + " " }}
    onCountChanged: if (count === 5) stdout = other
}}"#
    ));
    let_it_end(&o);
    let log = || o.get_named("log").unwrap().text().to_string();
    until(&o, || log().contains("exited"));
    assert_eq!(log(), numbers("", 20) + "exited0 ");
}
/// Each time it is to run again once it has ended.
#[cfg(unix)]
#[test]
fn a_process_unloaded_by_a_handler_does_nothing_more() {
    for (last, expected) in [("2", "1 2 "), ("collected", "1 2 3 collected "), ("exited", "1 2 3 collected exited ")] {
        let o = qml(&format!(
            r#"import QtQuick
import Quickshell.Io
Scope {{
    id: root
    property string log: ""
    property var process: loader.item
    function add(what) {{
        log += what + " "
        if (what === "1") {{ process.running = false; process.running = true }}
        if (what === "{last}") loader.active = false
    }}
    property var lines: SplitParser {{ onRead: line => root.add(line) }}
    property var all: StdioCollector {{ onStreamFinished: root.add("collected") }}
    Loader {{
        id: loader
        sourceComponent: Process {{ command: ["seq", "1", "3"]; running: true; stdout: root.lines; stderr: root.all }}
    }}
    Connections {{ target: loader.item; function onExited() {{ root.add("exited") }} }}
}}"#
        ));
        let process = o.get_named("process").unwrap().as_object().unwrap();
        let_it_end(&process);
        // It goes at the next turn.
        while o.get_named("process").unwrap().as_object().is_some() {
            o.engine().poll();
        }
        assert_eq!(&*o.get_named("log").unwrap().text(), expected);
        assert_eq!(process.get_named("running").unwrap().truthy(), last == "2", "started again");
    }
}
/// What it got before goes with it.
#[cfg(unix)]
#[test]
fn a_collector_replaced_by_its_own_handler_leaves_nothing_to_the_next() {
    let o = qml(r#"import Quickshell.Io
Process {
    id: process
    property string log: ""
    property bool done: false
    property var next: SplitParser { onRead: part => process.log += part }
    command: ["echo", "some"]
    running: true
    stdout: StdioCollector { waitForEnd: false; onDataChanged: { process.log += "live "; process.stdout = process.next } }
    onExited: done = true
}"#);
    until(&o, || o.get_named("done").unwrap().truthy());
    assert_eq!(&*o.get_named("log").unwrap().text(), "live ");
}
#[cfg(unix)]
#[test]
fn a_process_ahead_of_its_reader_loses_nothing() {
    let o = qml(r#"import Quickshell.Io
Process {
 property int code: -1
 command: ["/bin/sh", "-c", "yes | head -c 2000000"]
 running: true
 stdout: StdioCollector {}
 onExited: c => code = c
 property int length: stdout.text.length
}"#);
    until(&o, || o.get_named("code").unwrap().number() == 0.);
    assert_eq!(o.get_named("length").unwrap().number(), 2_000_000.);
}
/// Slashes are fine for a pipe's name too, and need nothing in a string.
fn socket_path(dir: &tempfile::TempDir) -> String {
    dir.path().join("test.sock").to_str().unwrap().replace('\\', "/")
}
#[test]
fn a_socket_sends_a_lot_before_it_closes() {
    let d = tempfile::tempdir().unwrap();
    let o = qml(&r#"import Quickshell.Io
Scope {
 id: root
 property string log: ""
 property int got: 0
 SocketServer {
 path: "PATH"; active: true
 onActiveStatusChanged: if (active) client.connected = true
 handler: Socket {
  id: peer
  onConnectionStateChanged: log += connected ? "in " : "out "
  parser: SplitParser { onRead: s => { got = s.length; peer.write("y".repeat(3000000) + "\n") } }
 }
 }
 Socket { id: client; path: "PATH"; onConnectionStateChanged: {
  if (connected) client.write("x".repeat(3000000) + "\n")
  else log += "gone "
 }
 parser: SplitParser { onRead: s => { log += "back" + s.length + " "; client.write("z".repeat(2000000) + "\n"); client.connected = false } } }
}"#
    .replace("PATH", &socket_path(&d)));
    // The server's side says that the client left.
    o.engine().on_warning(|e| assert!(e.message.ends_with("PeerClosedError"), "{e}"));
    until(&o, || {
        let log = o.get_named("log").unwrap().text();
        o.get_named("got").unwrap().number() == 2_000_000. && log.contains("out") && log.contains("gone ")
    });
    let log = o.get_named("log").unwrap().text();
    assert!(log.starts_with("in back3000000 ") && log.contains("gone "), "{log}");
    o.destroy();
}
#[test]
fn a_socket_without_a_server_says_so() {
    let d = tempfile::tempdir().unwrap();
    let o = qml(&r#"import Quickshell.Io
Socket { path: "PATH"; property int code: -9; onError: e => code = e }"#
        .replace("PATH", &socket_path(&d)));
    let warned = warnings(&o);
    o.assign(o.ty().slot(dux_engine::Atom::new("connected")).unwrap(), true.into()).unwrap();
    until(&o, || o.get_named("code").unwrap().number() == 2.);
    assert!(warned.borrow().last().unwrap().ends_with("QLocalSocket::ServerNotFoundError"), "{warned:?}");
    o.destroy();
}
#[test]
fn sockets() {
    let d = tempfile::tempdir().unwrap();
    let o = qml(&r#"import Quickshell.Io
Scope {
 id: root
 property string answer: ""
 SocketServer {
 path: "PATH"; active: true
 onActiveStatusChanged: if (active) client.connected = true
 handler: Socket { id: peer; parser: SplitParser { onRead: s => peer.write(s + "!\n") } }
 }
 Socket { id: client; path: "PATH"; onConnectionStateChanged: if (connected) write("echo\n")
 parser: SplitParser { onRead: s => {
    if (s === "echo!") { client.write("pa"); client.write("ge\nnext\n") }
    else root.answer += s
 } } }
}"#
    .replace("PATH", &socket_path(&d)));
    until(&o, || o.get_named("answer").unwrap().text().as_ref() == "page!next!");
    o.destroy();
}
#[test]
fn ipc() {
    use dux_services::ipc::{IpcRegistry, IpcValue};
    let o = qml(r#"import Quickshell.Io
IpcHandler {
 target: "app"
 property int count: 2
 signal reported(int n)
 function add(n: int): int { count += n; reported(count); return count }
}"#);
    let seen = Rc::new(Cell::new(0));
    let copy = seen.clone();
    o.engine().provide(Rc::new(IpcSignalHandler(Rc::new(move |t, s, v| {
        assert_eq!((t, s), ("app", "reported"));
        if let IpcValue::Int(n) = v {
            copy.set(*n)
        }
    }))));
    let mut registry = ipc_registry(o.engine());
    assert_eq!(registry.targets()[0].functions[0].arguments[0].1, "int");
    assert_eq!(registry.target("app").unwrap().functions[0].name, "add");
    let enabled = o.ty().slot(dux_engine::Atom::new("enabled")).unwrap();
    o.set(enabled, false);
    assert!(registry.target("app").is_none());
    o.set(enabled, true);
    assert!(matches!(registry.call("app", "add", vec![IpcValue::Int(3)]), IpcValue::Int(5)));
    assert_eq!(seen.get(), 5);
    assert!(matches!(registry.read_property("app", "count"), IpcValue::Int(5)));
    o.destroy();
    assert!(registry.targets().is_empty());
}
#[test]
fn ipc_handlers_of_one_target() {
    use dux_services::ipc::{IpcRegistry, IpcValue};
    let o = qml(r#"import Quickshell.Io
Item {
 id: root
 property Component more: IpcHandler { target: "app"; function which(): int { return 2 } }
 property var second
 IpcHandler { id: first; target: "app"; function which(): int { return 1 } }
 function add() { second = more.createObject(root) }
 function toggle() { first.enabled = false; first.enabled = true }
 function drop() { second.destroy() }
}"#);
    let warned = warnings(&o);
    let mut registry = ipc_registry(o.engine());
    let mut which = || match registry.call("app", "which", Vec::new()) {
        IpcValue::Int(n) => n,
        _ => 0,
    };
    let run = |f: &str| _ = o.engine().invoke(&o, f, &[]).unwrap().unwrap();
    run("add");
    assert_eq!(which(), 1);
    assert_eq!(
        warned.take(),
        [
            "QML IpcHandler: Handler was registered but will not be used because another handler is registered for target app"
        ]
    );
    run("toggle");
    assert_eq!((which(), warned.take().len()), (2, 1));
    run("drop");
    let which = RefCell::new(which);
    until(&o, || (which.borrow_mut())() == 1);
}
#[test]
fn ipc_members_that_cannot_be_used() {
    let o = qml(r#"import Quickshell.Io
Item {
 property Component some: IpcHandler {
  property var data
  signal two(int a, int b)
  signal odd(url u)
  function none() {}
  function any(a): void {}
  function list(a: string, b: url): string { return "" }
  function gives(): date { return new Date() }
 }
 function add() { some.createObject(this) }
}"#);
    let warned = warnings(&o);
    o.engine().invoke(&o, "add", &[]).unwrap().unwrap();
    let expected = [
        "Error parsing function \"any\": Type of argument 1 (a: QVariant) cannot be used across IPC.",
        "Error parsing function \"list\": Type of argument 2 (b: QUrl) cannot be used across IPC.",
        "Error parsing function \"gives\": Return type (QDateTime) cannot be used across IPC.",
        "Error parsing signal \"two\": Due to technical limitations, IPC signals can have at most one argument.",
        "Error parsing signal \"odd\": Type of argument (u: QUrl) cannot be used across IPC.",
        "Error parsing property \"data\": Type QVariant cannot be used across IPC.",
        "This IPC handler is enabled but no target is set. This means it is effectively inoperable.",
    ];
    assert_eq!(warned.take(), expected.map(|e| format!("QML IpcHandler: {e}")));
}
#[test]
fn generations() {
    let doc = r#"ShellRoot {
 property string log: ""
 property int answer: p.count
 LazyLoader { active: true; Scope {
 PersistentProperties { id: pp; property int value: 3 }
 } }
 property int fixed: p.fixed
 property var when: p.day?.getTime()
 PersistentProperties { id: p; property int count: 2; property var day; readonly property int fixed: 1; onLoaded: log += "l"; onReloaded: log += "r" }
 function change() { p.count = 17; p.day = new Date(5) }
 function later() { const day = p.day; day.setTime(10); p.count = p.day.getTime() }
 }"#;
    let old = qml(doc);
    old.engine().invoke(&old, "change", &[]).unwrap().unwrap();
    let new = make(doc.replace("int fixed: 1", "int fixed: 5").leak());
    reload(&new, Some(&old));
    assert_eq!(new.get_named("answer").unwrap().number(), 17.);
    assert_eq!(new.get_named("when").unwrap().number(), 5.);
    new.engine().invoke(&new, "later", &[]).unwrap().unwrap();
    assert_eq!(new.get_named("answer").unwrap().number(), 10.);
    assert_eq!(new.get_named("fixed").unwrap().number(), 5.);
    assert_eq!(&*new.get_named("log").unwrap().text(), "lr");
    old.destroy();
    post_reload(new.engine());
    reload_finished(new.engine(), Ok(()));
}
#[test]
fn widgets() {
    let o = qml("import Quickshell.Widgets\nWrapperItem { margin: 5; Item { implicitWidth: 20; implicitHeight: 10 } }");
    assert_eq!(o.get_named("implicitWidth").unwrap().number(), 30.);
    assert_eq!(o.get_named("child").unwrap().as_object().unwrap().get_named("x").unwrap().number(), 5.);
    let i = qml("import Quickshell.Widgets\nIconImage { implicitSize: 42 }");
    assert_eq!(i.get_named("actualSize").unwrap().number(), 42.);
    for name in ["ClippingRectangle", "WrapperRectangle", "ClippingWrapperRectangle"] {
        let _ = qml(&format!("import Quickshell.Widgets\n{name} {{ Item {{ implicitWidth: 12 }} }}"));
    }
}
#[test]
fn clipping_rectangle() {
    let o = qml(
        "import QtQuick\nimport Quickshell.Widgets\nClippingRectangle { width: 40; height: 30; radius: 10; border.width: 2; border.color: 'red'; Item { objectName: 'in' } }",
    );
    let clips = |o: &Obj| {
        fn find(l: &dux_scene::DisplayList, out: &mut Vec<dux_scene::Clip>) {
            for c in &l.cmds {
                match c {
                    dux_scene::Cmd::PushClip(c) => out.push(c.clone()),
                    dux_scene::Cmd::List(l) | dux_scene::Cmd::Group(l) | dux_scene::Cmd::Child { list: l, .. } => {
                        find(l, out);
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        find(&dux_quick::item::tree(o), &mut out);
        out
    };
    let within = dux_scene::Rect { x: 2., y: 2., w: 36., h: 26. };
    assert_eq!(clips(&o), [dux_scene::Clip { rect: within, radii: [8.; 4] }]);
    let set = |name, v: Value| o.set(o.ty().slot(dux_engine::Atom::new(name)).unwrap(), v);
    set("topLeftRadius", 5.0.into());
    assert_eq!(clips(&o)[0].radii, [3., 8., 8., 8.]);
    set("contentUnderBorder", true.into());
    let all = dux_scene::Rect { x: 0., y: 0., w: 40., h: 30. };
    assert_eq!(clips(&o), [dux_scene::Clip { rect: all, radii: [5., 10., 10., 10.] }]);
}
#[test]
fn screen_identity() {
    let root = qml("Scope { property int w: Quickshell.screens.length ? Quickshell.screens[0].width : 0 }");
    let o = root.engine().singleton(&root.engine().native_type(&GLOBAL)).unwrap();
    let mut s = dux_scene::Screen {
        id: 1,
        name: "test".into(),
        manufacturer: String::new(),
        model: String::new(),
        serial: String::new(),
        geometry: dux_scene::Rect { x: 0., y: 0., w: 640., h: 480. },
        available: Default::default(),
        scale: 2.,
        physical_mm: Default::default(),
        refresh_hz: 60.,
        orientation: 2,
    };
    sync_screens(&o, vec![s.clone()]);
    let first = values(&o, &o.get(global::SCREENS))[0].clone();
    s.geometry.w = 800.;
    sync_screens(&o, vec![s]);
    assert!(first.same(&values(&o, &o.get(global::SCREENS))[0]));
    assert_eq!(root.get_named("w").unwrap().number(), 800.);
    sync_screens(&o, vec![]);
    assert_eq!(root.get_named("w").unwrap().number(), 0.);
}
#[test]
fn calendar_window() {
    let o = qml(r#"FloatingWindow {
 id: win
 visible: true
 title: "Calendar"
 minimumSize: Qt.size(560, 400)
 implicitWidth: 1100
 implicitHeight: 820
 surfaceFormat.opaque: false
 color: "transparent"
 Item { id: body; anchors.fill: parent; property bool attached: QsWindow.window === win }
 property bool ok: body.attached && body.width === 1100 && contentItem.height === 820
 onClosed: visible = false
 Timer {}
 Component { id: more; Item {} }
 function changed() {
     data.push(more.createObject(null))
     const now = contentItem.children.length, last = data.pop()
     return [now, last.parent, contentItem.children.length, data[data.length - 1] === body].join()
 }
 }"#);
    assert!(o.get_named("ok").unwrap().truthy());
    assert_eq!(o.engine().invoke(&o, "changed", &[]).unwrap().unwrap().text().as_ref(), "2,,1,true");
}
// Only Linux has panels.
#[cfg(target_os = "linux")]
#[test]
fn focus_before_window_is_shown() {
    let o = qml(r#"PanelWindow {
        visible: false
        FocusScope { id: scope; Item { id: field } }
        Component.onCompleted: field.forceActiveFocus()
        property bool ok: !contentItem.focus && scope.focus && field.focus && !field.activeFocus
    }"#);
    assert!(o.get_named("ok").unwrap().truthy());
}

#[test]
fn popup_anchor_text() {
    let o = qml(r#"PopupWindow {
        anchor.rect: Qt.rect(12.7, -5.8, 20.2, 30.6)
        anchor.margins { left: 4; right: 5; top: 6; bottom: 7 }
        property bool ok: false
        Component.onCompleted: {
            const r = anchor.rect
            ok = String(r) === "Box(12, -5, 20, 30, 20, 30)"
                && anchor.margins.toString() === "Margins(4, 5, 6, 7)"
            anchor.rect.x = 9
            ok = ok && "" + r === "Box(9, -5, 20, 30, 20, 30)"
        }
    }"#);
    assert!(o.get_named("ok").unwrap().truthy());
}

#[test]
fn popup_anchor_rect() {
    let o = qml(r#"PopupWindow {
        property int changes: 0
        anchor.onRectChanged: changes++
        property real leftEdge: 12.7
        anchor.rect: Qt.rect(leftEdge, -5.9, 20.2, 30.6)
        property bool ok: false
        Component.onCompleted: {
            let r = anchor.rect
            ok = r.x === 12 && r.y === -5 && r.w === 20 && r.h === 30
                && r.width === 20 && r.height === 30
            leftEdge = 7
            ok = ok && anchor.rect.x === 7 && relativeX === 7
            anchor.rect = Qt.rect(1, 2, 3, 4)
            changes = 0
            anchor.rect = Qt.rect(1, 2, 3, 4)
            anchor.rect.width = 8
            ok = ok && anchor.rect.w === 8 && anchor.rect.height === 4
            anchor.rect = undefined
            ok = ok && anchor.rect.x === 0 && anchor.rect.h === 0 && changes === 1
        }
    }"#);
    assert!(o.get_named("ok").unwrap().truthy());
}

#[test]
fn popup() {
    let o = qml(r#"FloatingWindow {
 id: win
 PopupWindow { id: popup; grabFocus: true; anchor.window: win; anchor.edges: Edges.Left | Edges.Top }
 Component.onCompleted: { popup.anchor.rect.x = 12; popup.anchor.margins.top = 2; popup.anchor.updateAnchor() }
 property bool ok: popup.parentWindow === win && popup.relativeX === 12 && !popup.visible
 }"#);
    assert!(o.get_named("ok").unwrap().truthy());
}
#[test]
fn fallback() {
    let o = qml(r#"import Quickshell.Wayland
 FloatingWindow {
 title: "Test"
 BackgroundEffect.blurRegion: Region { id: mask; width: 40; height: 30; radius: 4
 Region { width: 16; height: 30; intersection: Intersection.Intersect } }
 property var region: mask
 property int count: ToplevelManager.toplevels.values.length
 property string current: count ? ToplevelManager.toplevels.values[0].title : ""
 }"#);
    assert_eq!(o.get_named("current").unwrap().text().as_ref(), "Test");
    let spans = region::rectangles(&o.get_named("region").unwrap().as_object().unwrap());
    assert!(spans.len() > 1 && spans.iter().all(|r| r.right() <= 16.));
    o.set(window::window::VISIBLE, false);
    assert_eq!(o.get_named("count").unwrap().number(), 0.);
}
#[test]
fn own_windows_are_announced_as_they_come_and_go() {
    let o = qml(r#"import Quickshell.Wayland
 FloatingWindow {
     id: win
     title: "Own"
     visible: false
     property string log
     function note(what, object, index) { log += [what, object.title, index, ToplevelManager.toplevels.values.length] + " " }
     property FloatingWindow other: FloatingWindow { title: "Other"; visible: false }
     property bool meddles: false
     function start(meddle) { log = ""; meddles = meddle }
     Connections {
         target: ToplevelManager.toplevels
         function onObjectInsertedPre(object, index) {
             win.note("inserting", object, index)
             if (win.meddles) { win.meddles = false; win.title = "Again"; win.other.visible = true }
         }
         function onObjectInsertedPost(object, index) { win.note("inserted", object, index) }
         function onObjectRemovedPre(object, index) { win.note("removing", object, index) }
         function onObjectRemovedPost(object, index) { win.note("removed", object, index) }
     }
 }"#);
    let log = || o.get_named("log").unwrap().text().trim_end().to_owned();
    o.set(window::window::VISIBLE, true);
    assert_eq!(log(), "inserting,Own,0,0 inserted,Own,0,1");
    o.set(window::floating::TITLE, "Renamed");
    o.set(window::window::VISIBLE, false);
    assert_eq!(log(), "inserting,Own,0,0 inserted,Own,0,1 removing,Renamed,0,1 removed,Renamed,0,0");
    // What a handler does to the windows waits until the list has changed.
    let start = |meddle: bool| drop(o.engine().invoke(&o, "start", &[meddle.into()]).unwrap());
    start(true);
    o.set(window::window::VISIBLE, true);
    assert_eq!(log(), "inserting,Renamed,0,0 inserted,Renamed,0,1 inserting,Other,1,1 inserted,Other,1,2");
    start(false);
    o.set(window::window::VISIBLE, false);
    assert_eq!(log(), "removing,Again,0,2 removed,Again,0,1");
}
#[test]
fn scripts_add_properties_to_native_objects_only() {
    let o = qml(r#"import QtQuick
import Quickshell.Wayland
FloatingWindow {
    id: win
    property string said
    function attempt(o) {
        try { o.address = { n: 1 } } catch (e) { return String(e) }
        o.address.n++
        return [o.address.n, "address" in o, Object.keys(o).includes("address"), delete o.address, o.address].join()
    }
    Component.onCompleted: {
        const window = ToplevelManager.toplevels.values[0]
        said = [attempt(window), attempt(win), attempt(ToplevelManager)].join("|")
        window.address = "ab"
    }
    function again() { return ToplevelManager.toplevels.values[0].address }
}"#);
    let refused = "Error: Cannot assign to non-existent property \"address\"";
    assert_eq!(o.get_named("said").unwrap().text().as_ref(), format!("2,true,true,true,|{refused}|{refused}"));
    let again = o.engine().invoke(&o, "again", &[]).unwrap().unwrap();
    assert_eq!(again.text().as_ref(), "ab");
}
#[test]
fn power_defaults() {
    let o = qml(r#"import Quickshell.Services.UPower
Scope { property bool ok: !UPower.onBattery && !UPower.displayDevice.ready && UPower.devices.values.length === 0 && PowerProfiles.profile === PowerProfile.Balanced && UPowerDeviceState.toString(UPowerDeviceState.FullyCharged) === "Fully Charged" }"#);
    assert!(o.get_named("ok").unwrap().truthy());
}
#[test]
fn scene_window() {
    use dux_scene::{Size, WindowEvent, WindowHandler};
    let o = qml(
        "FloatingWindow { property bool drawn: false; Component.onCompleted: update(); onFrameSwapped: { requestActivate(); drawn = true } implicitWidth: 350; implicitHeight: 240; Rectangle { anchors.fill: parent; color: 'red' } }",
    );
    let content = o.obj(window::window::CONTENT).unwrap();
    let scene = dux_quick::scene::of(&content).unwrap();
    assert_eq!(scene.owner().unwrap().id(), o.id());
    assert_eq!(scene.size(), Size::new(350., 240.));
    let surface = window::Surface(o.downgrade());
    surface.event(WindowEvent::Resized(Size::new(550., 300.)));
    assert_eq!(scene.size(), Size::new(550., 300.));
    assert!(surface.frame(std::time::Instant::now()).is_some());
    assert!(!o.get_named("drawn").unwrap().truthy());
    o.engine().poll();
    assert!(o.get_named("drawn").unwrap().truthy());
    surface.event(WindowEvent::CloseRequested);
    assert!(!o.flag(window::window::VISIBLE));
}
#[cfg(target_os = "linux")]
#[test]
fn layer_with_a_backing_window_swap_listener_waits_for_a_canvas() {
    use dux_scene::WindowHandler;
    let o = qml(r#"import QtQuick.Window
PanelWindow {
    id: layer
    property bool watching: false
    Item { id: child }
    Connections {
        target: layer.watching ? child.Window.window : null
        function onFrameSwapped() { layer.watching = false }
    }
}"#);
    let surface = window::Surface(o.downgrade());
    assert!(surface.can_prepare_frame());
    let watching = o.ty().slot(dux_engine::Atom::new("watching")).unwrap();
    o.set(watching, true);
    assert!(!surface.can_prepare_frame());
    o.set(watching, false);
    assert!(surface.can_prepare_frame());
}

#[test]
fn the_window_behind_a_shell_window() {
    use dux_scene::{WindowEvent, WindowHandler};
    let o = qml(r#"import QtQuick.Window
FloatingWindow {
    id: win
    implicitWidth: 350; implicitHeight: 240; title: "Shell"
    property var log: []
    property var behind: first.Window.window
    property Item back: null
    property int closes: 0
    onClosed: closes++
    function borrow() { back = first.Window.window?.activeFocusItem ?? null; second.forceActiveFocus() }
    function give() { back.forceActiveFocus() }
    function facts() {
        const w = behind
        return [w !== win, w === second.Window.window, QsWindow.window === win, w.title, w.width, w.height, w.flags,
            w.contentItem === win.contentItem, w.visible, w.active].join()
    }
    function takeLog() { return log.splice(0).join() }
    function drawAgain() { behind.update() }
    function shut() { behind.close() }
    FocusScope { id: first; focus: true }
    FocusScope { id: second }
    Connections {
        target: win.behind
        function onAfterAnimating() { win.log.push("animated") }
        function onAfterRendering() { win.log.push("rendered") }
        function onFrameSwapped() { win.log.push("swapped") }
        function onActiveChanged() { win.log.push("active " + win.behind.active) }
        function onActiveFocusItemChanged() { win.log.push("focus " + (win.behind.activeFocusItem === first)) }
    }
}"#);
    let call = |name: &str| o.engine().invoke(&o, name, &[]).unwrap().unwrap().text().to_string();
    let log = || call("takeLog");
    let surface = window::Surface(o.downgrade());
    surface.event(WindowEvent::Shown);
    dux_quick::scene::of(&o.obj(window::window::CONTENT).unwrap()).unwrap().set_visibility(2);
    surface.event(WindowEvent::ActiveChanged(true));
    assert_eq!(call("facts"), "true,true,true,Shell,350,240,1,true,true,true");
    assert_eq!(log(), "focus true,active true");
    call("borrow");
    call("give");
    assert_eq!(log(), "focus false,focus true");
    surface.frame(std::time::Instant::now());
    o.engine().poll();
    log();
    // Nothing to draw, until code asks for a frame.
    assert!(surface.frame(std::time::Instant::now()).is_none());
    assert_eq!(log(), "animated");
    call("drawAgain");
    assert!(surface.frame(std::time::Instant::now()).is_some());
    o.engine().poll();
    assert_eq!(log(), "animated,rendered,swapped");
    call("shut");
    assert_eq!(o.get_named("closes").unwrap().number(), 1.0);
    assert!(!o.flag(window::window::VISIBLE));
}
#[test]
fn wrapper_mouse_area() {
    let o = qml("import Quickshell.Widgets\nWrapperMouseArea { margin: 5; Item { implicitWidth: 20 } }");
    assert_eq!(o.get_named("implicitWidth").unwrap().number(), 30.);
}

#[test]
fn calendar_focus_and_close() {
    use dux_scene::{WindowEvent, WindowHandler};
    let o = qml(r#"import Quickshell.Wayland
 FloatingWindow {
     appId: "dev.duxlabs.calendar"
     property bool focused: ToplevelManager.activeToplevel?.appId === appId
     property int closes: 0
     onClosed: closes++
     onMinimizedChanged: if (minimized) {
         for (const t of ToplevelManager.toplevels.values) {
             if (t.appId === "dev.duxlabs.calendar") {
                 t.activate()
                 t.close()
                 break
             }
         }
     }
 }"#);
    let surface = window::Surface(o.downgrade());
    surface.event(WindowEvent::ActiveChanged(true));
    assert!(o.get_named("focused").unwrap().truthy());
    o.set(window::floating::MINIMIZED, true);
    assert_eq!(o.get_named("closes").unwrap().number(), 1.);
    assert!(!o.flag(window::window::VISIBLE));
    assert!(!o.get_named("focused").unwrap().truthy());
}

#[test]
fn file_watch_follows_a_missing_directory_and_atomic_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config/settings");
    let o = qml(&r#"import Quickshell.Io
        FileView {
            path: "PATH"; preload: false; watchChanges: true
            property int changes: 0
            onFileChanged: changes++
        }"#
    .replace("PATH", &in_qml(&path)));
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "first").unwrap();
    until(&o, || o.get_named("changes").unwrap().number() > 0.);
    let before = o.get_named("changes").unwrap().number();
    drop(crate::file::atomic_write(&path, b"second").unwrap());
    until(&o, || o.get_named("changes").unwrap().number() > before);
    o.destroy();
    o.engine().shut_down();
}

#[test]
fn missing_file_warning_uses_the_local_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing");
    let o = qml("import Quickshell.Io\nFileView { blockLoading: true }");
    let warned = warnings(&o);
    o.assign(o.ty().slot(dux_engine::Atom::new("path")).unwrap(), Value::str(format!("file://{}", path.display())))
        .unwrap();
    o.engine().invoke(&o, "waitForJob", &[]).unwrap().unwrap();
    assert!(warned.borrow()[0].ends_with(&format!("Read of {} failed: File does not exist.", path.display())));
    o.destroy();
    o.engine().shut_down();
}

#[cfg(unix)]
#[test]
fn a_file_view_reads_only_files() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    for path in [&pipe, std::path::Path::new("/dev/null")] {
        let o = qml(&format!(
            r#"import Quickshell.Io
            FileView {{ path: "{}"; printErrors: false; property int failure: 0; onLoadFailed: code => failure = code }}"#,
            path.display()
        ));
        until(&o, || o.get_named("failure").unwrap().number() == 4.);
        assert!(!o.get_named("loaded").unwrap().truthy());
        o.destroy();
    }
}

#[test]
fn script_model_steps() {
    let o = qml(r#"Item {
 id: root
 property var list: ["a", "b", "c", "d"]
 property var log: []
 property int made: 0
 function note(...all) { log.push(all.join(" ")); }
 function told() { const all = log.join("; "); log = []; return all; }
 ScriptModel { id: model; values: root.list; onValuesChanged: root.note("values", values.length) }
 ScriptModel { id: keyed; objectProp: "id"; values: [{ id: 1, n: "x" }, { id: 2, n: "y" }] }
 Repeater { id: items; model: model; Item { required property var modelData; Component.onCompleted: root.made++ } }
 Repeater { id: records; model: keyed; Item { required property var modelData; Component.onCompleted: root.made++ } }
 Connections {
  target: model
  function onRowsAboutToBeInserted(p, a, b) { root.note("inserting", a, b, model.rowCount()); }
  function onRowsInserted(p, a, b) { root.note("inserted", a, b, model.values.length); }
  function onRowsAboutToBeRemoved(p, a, b) { root.note("removing", a, b, model.rowCount()); }
  function onRowsRemoved(p, a, b) { root.note("removed", a, b, model.values.length); }
  function onRowsMoved(p, a, b, q, to) { root.note("moved", a, b, to); }
  function onDataChanged(a, b, roles) { root.note("data", a.row, b.row, roles); }
  function onModelReset() { root.note("reset"); }
 }
 property string steps
 property string kept
 Component.onCompleted: {
  steps = stepped();
  kept = keep();
 }
 function stepped() {
  const out = [];
  const go = list => { root.list = list; out.push(told() + " = " + model.values.join("")); };
  told();
  go(["a", "c", "d"]);
  go(["d", "a", "c"]);
  go(["d", "x", "y", "a", "c", "z"]);
  go(["d", "x", "y", "a", "c", "z"]);
  go([]);
  return out.join("\n");
 }
 function keep() {
  const first = records.itemAt(0), before = made;
  keyed.values = [{ id: 3, n: "z" }, { id: 1, n: "changed" }];
  return [records.itemAt(1) === first, first.modelData.n, made - before, keyed.data(keyed.index(0, 0), 256).n].join(" ");
 }
 }"#);
    let steps = "removing 1 1 4; removed 1 1 3; values 3 = acd
moved 2 2 0; values 3 = dac
inserting 1 2 3; inserted 1 2 5; inserting 5 5 5; inserted 5 5 6; values 6 = dxyacz
 = dxyacz
removing 0 5 6; removed 0 5 0; values 0 = ";
    assert_eq!(&*o.get_named("steps").unwrap().text(), steps);
    assert_eq!(&*o.get_named("kept").unwrap().text(), "true changed 1 z");
}

#[test]
fn a_script_model_only_keeps_the_same_regexp() {
    let o = qml(r#"Item {
 id: root
 property var pattern: /abc/i
 ScriptModel { id: model; values: [{ pattern: root.pattern }] }
 Repeater { id: items; model: model; Item { required property var modelData } }
 property string kept
 Component.onCompleted: {
  const first = items.itemAt(0);
  model.values = [{ pattern: root.pattern }];
  const shared = items.itemAt(0) === first;
  model.values = [{ pattern: /abc/i }];
  kept = [shared, items.itemAt(0) === first].join(" ");
 }
 }"#);
    assert_eq!(&*o.get_named("kept").unwrap().text(), "true false");
}

#[test]
fn a_script_model_compares_dates_by_identity() {
    let o = qml(r#"Item {
 id: root
 property var day: new Date(2026, 1, 1)
 ScriptModel { id: model; values: [{ of: [root.day] }] }
 Repeater { id: items; model: model; Item { required property var modelData } }
 property string kept
 Component.onCompleted: {
  const first = items.itemAt(0);
  model.values = [{ of: [root.day] }];
  const shared = items.itemAt(0) === first;
  model.values = [{ of: [new Date(root.day.getTime())] }];
  const fresh = items.itemAt(0);
  model.values = [{ of: [new Date(2026, 1, 2)] }];
  kept = [shared, fresh === first, items.itemAt(0) === fresh].join(" ");
 }
 }"#);
    assert_eq!(&*o.get_named("kept").unwrap().text(), "true false false");
}

/// The launcher marks what a search found by writing into the items it keeps, and sets its list again. A row that
/// stays then has the same item, which a `var` doesn't tell again, so it shows the older search as with Qt 6.12.
/// Until Qt 6.8 a `var` told of every write.
#[test]
fn launcher_rows_show_the_search_that_made_them() {
    let text = include_str!("../tests/highlights.qml");
    let o = qml(text.split_once("import Quickshell\n").unwrap().1);
    // Recorded with dux-qt-runtime on Qt 6.12.1.
    let qt = "\
list f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list fi: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list fi: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list : <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list : <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list fir: <b>F</b>irefox true 1
list f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list : <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list not set: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
list set again: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
grid f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
grid fi: <b>Fi</b>les true 1, <b>Fi</b>refox true 1, <b>Fi</b>sh true 1
grid fi: <b>Fi</b>les true 1, <b>Fi</b>refox true 1, <b>Fi</b>sh true 1
grid : Files false 1, Firefox false 1, Fish false 1
grid : Files false 1, Firefox false 1, Fish false 1
grid fir: <b>Fir</b>efox true 1
grid f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
grid : Files false 1, Firefox false 1, Fish false 1
grid f: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
grid not set: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1
grid set again: <b>F</b>iles true 1, <b>F</b>irefox true 1, <b>F</b>ish true 1";
    assert_eq!(&*o.get_named("told").unwrap().text(), qt);
}

// Recorded by running tests/loaders/*.qml with dux-qt-runtime (Qt 6.8.3).
// Replace the recording timers with explicit event, frame and idle boundaries.
#[test]
fn loader_turns() {
    use std::time::{Duration, Instant};
    macro_rules! check {
        ($name:literal) => {{
            let input = include_str!(concat!("../tests/loaders/", $name, ".qml"));
            let mut source =
                input.lines().filter(|l| !l.contains("Timer { running: true;")).collect::<Vec<_>>().join("\n");
            source = source.trim_start_matches("import QtQuick\nimport Quickshell\n").to_owned();
            let o = qml(&source);
            let e = o.engine();
            if source.contains("function start()") {
                e.invoke(&o, "start", &[]).unwrap().unwrap();
            }
            let now = Instant::now();
            for i in 1..=6 {
                e.poll_events();
                dux_quick::clock::tick(e, now + Duration::from_millis(i * 17));
                if !e.has_deferred() {
                    // The trace was recorded with enough time to finish the
                    // loaders in this frame, even if it takes several slices.
                    let end = Instant::now() + Duration::from_secs(1);
                    while e.has_incubators() {
                        assert!(Instant::now() < end, "incubating {}", $name);
                        e.incubate_until(end);
                    }
                }
            }
            assert_eq!(
                o.get_named("trace").unwrap().text().trim(),
                include_str!(concat!("../tests/loaders/", $name, ".out")).trim(),
                "{}",
                $name
            );
            o.destroy();
            e.shut_down();
        }};
    }
    check!("order");
    check!("cancel");
    check!("nested");
    check!("frames");
    check!("dying");
}

#[cfg(unix)]
#[test]
fn closing_a_server_leaves_a_replacement_at_its_path_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.sock");
    let o = qml(&format!(
        r#"import Quickshell.Io
SocketServer {{
    path: "{}"
    active: true
    handler: Component {{ Socket {{}} }}
    property bool listening: false
    onActiveStatusChanged: listening = active
}}"#,
        path.display()
    ));
    until(&o, || o.get_named("listening").unwrap().truthy());
    std::fs::remove_file(&path).unwrap();
    let _next = std::os::unix::net::UnixListener::bind(&path).unwrap();
    o.destroy();
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn a_process_can_ignore_being_stopped() {
    let o = qml(r#"import Quickshell.Io
Process {
    id: process
    property int code: -2
    command: ["/bin/sh", "-c", "trap '' TERM; echo ready; exec sleep 8"]
    running: true
    property int how
    stdout: SplitParser {
        onRead: line => {
            process.running = false
            wait.start()
        }
    }
    property Timer wait: Timer {
        interval: 50
        onTriggered: {
            process.how = process.running ? 1 : 2
            process.signal(9)
        }
    }
    onExited: n => code = n
}"#);
    until(&o, || o.get_named("code").unwrap().number() != -2.);
    assert_eq!(o.get_named("how").unwrap().number(), 1.);
    assert_eq!(o.get_named("code").unwrap().number(), 9.);
}

#[cfg(unix)]
#[test]
fn process_exit_drains_the_child_without_waiting_for_inherited_pipes() {
    let o = qml(r#"import Quickshell.Io
Process {
    property string result: ""
    command: ["/bin/sh", "-c", "sleep 8 & printf done"]
    running: true
    stdout: StdioCollector {}
    onExited: result = stdout.text
}"#);
    until(&o, || &*o.get_named("result").unwrap().text() == "done");
}

#[cfg(target_os = "linux")]
#[test]
fn destroying_process_unblocks_an_output_reader_without_more_engine_polls() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pid");
    let o = qml(&format!(
        r#"import Quickshell.Io
Process {{
    command: ["/bin/sh", "-c", "echo $$ > '{}'; exec yes"]
    running: true
}}"#,
        path.display()
    ));
    let start = std::time::Instant::now();
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(start.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    std::thread::sleep(std::time::Duration::from_millis(100));
    o.destroy();
    while std::path::Path::new(&format!("/proc/{pid}")).exists() {
        assert!(start.elapsed().as_secs() < 3);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(unix)]
#[test]
fn socket_buffers_a_large_write() {
    use std::io::Read;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("socket");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let o = qml(&format!(
        r#"import Quickshell.Io
Socket {{ path: "{}"; connected: true }}"#,
        path.display()
    ));
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let text = "x".repeat(5 * 1024 * 1024);
    o.engine().invoke(&o, "write", &[Value::str(&text)]).unwrap().unwrap();
    o.engine().invoke(&o, "write", &["!".into()]).unwrap().unwrap();
    let mut buffer = vec![0; text.len() + 1];
    peer.read_exact(&mut buffer).unwrap();
    assert_eq!(&buffer[..text.len()], text.as_bytes());
    assert_eq!(buffer[text.len()], b'!');
    o.destroy();
}

#[cfg(unix)]
#[test]
fn process_drains_a_large_write_before_closing_stdin() {
    let o = qml(r#"import Quickshell.Io
Process {
    command: ["wc","-c"]; stdinEnabled: true; running: true
    stdout: StdioCollector {}
    property int bytes: -1
    onExited: bytes=Number(stdout.text)
}"#);
    let text = "x".repeat(5 * 1024 * 1024);
    o.engine().invoke(&o, "write", &[Value::str(&text)]).unwrap().unwrap();
    o.set(o.ty().slot(dux_engine::Atom::new("stdinEnabled")).unwrap(), false);
    until(&o, || o.get_named("bytes").unwrap().number() >= 0.);
    assert_eq!(o.get_named("bytes").unwrap().number(), text.len() as f64);
    o.destroy();
}

#[cfg(unix)]
#[test]
fn a_server_answers_with_more_than_a_socket_holds() {
    use std::io::Read;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.sock");
    let o = qml(&format!(
        r#"import Quickshell.Io
SocketServer {{
    path: "{}"
    active: true
    property bool listening: false
    onActiveStatusChanged: listening = active
    handler: Socket {{ onConnectedChanged: if (connected) write("y".repeat(3000000) + "\n") }}
}}"#,
        path.display()
    ));
    until(&o, || o.get_named("listening").unwrap().truthy());
    let client = std::thread::spawn(move || {
        let mut s = std::os::unix::net::UnixStream::connect(path).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let (mut all, mut piece) = (0, [0; 65536]);
        while all < 3_000_001 {
            match s.read(&mut piece) {
                Ok(0) | Err(_) => break,
                Ok(n) => all += n,
            }
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        // Still open: the server warns when it closes.
        (all, s)
    });
    until(&o, || client.is_finished());
    assert_eq!(client.join().unwrap().0, 3_000_001);
    o.destroy();
}

/// The signal sequence and surviving delegates are observable even when the final values agree.
fn script_row_update(a: &str, b: &str, key: &str) -> String {
    let source = r#"Item {
        id: root
        property string events
        ScriptModel { id: rows; objectProp: "KEY" }
        Repeater { id: items; model: rows; Item { required property var modelData } }
        Connections {
            target: rows
            function onRowsInserted(p,a,b) { root.events += "I"+a+b }
            function onRowsRemoved(p,a,b) { root.events += "R"+a+b }
            function onRowsMoved(p,a,b,q,to) { root.events += "M"+a+b+to }
            function onDataChanged(a,b,r) { root.events += "D"+a.row+b.row }
            function onValuesChanged() { root.events += "V" }
        }
        Component.onCompleted: {
            rows.values = BEFORE
            const first = items.itemAt(0)
            events = ""
            rows.values = AFTER
            events += items.itemAt(0) === first ? " kept" : " replaced"
        }
    }"#;
    let o = qml(&source.replace("KEY", key).replace("BEFORE", a).replace("AFTER", b));
    o.get_named("events").unwrap().text().to_string()
}

#[test]
fn script_rows_with_undefined_keys_keep_the_delegate() {
    assert_eq!(script_row_update("[{k:undefined,a:1}]", "[{k:undefined,a:2}]", "k"), "D00V kept");
    assert_eq!(script_row_update("[{a:1}]", "[{a:2}]", "k"), "I00R11V replaced");
    assert_eq!(script_row_update("[{k:undefined,a:1}]", "[Object.create({k:undefined})]", "k"), "D00V kept");
}

#[test]
fn script_rows_compare_non_enumerable_properties_and_sparse_lengths() {
    assert_eq!(script_row_update("[[1,,]]", "[[1]]", ""), "I00R11V replaced");
    assert_eq!(
        script_row_update(
            "[Object.defineProperty({k:1},'h',{value:1})]",
            "[Object.defineProperty({k:1},'h',{value:2})]",
            "",
        ),
        "I00R11V replaced"
    );
}

#[test]
fn script_rows_compare_fields_after_a_throwing_getter() {
    let a = "[{get bad(){throw 3}, tail:1}]";
    assert_eq!(script_row_update(a, "[{bad:undefined, tail:1}]", ""), "D00V kept");
    assert_eq!(script_row_update(a, "[{get bad(){throw 3}, tail:2}]", ""), "I00R11V replaced");
}

/// Linux thread CPU time for structural updates with fresh objects. Run optimized with --ignored --nocapture.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement"]
fn script_update_cost() {
    fn cpu() -> u64 {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }
    for n in [50, 500, 5000] {
        for case in ["equal", "one", "replace", "reverse"] {
            let o = qml(&r#"Item {
                property int turn: 0
                property var a
                property var b
                ScriptModel { id: rows }
                function list(second) {
                    const out = []
                    for (let i=0; i<SIZE; ++i) {
                        let j = i
                        if (second && "CASE" === "reverse") j = SIZE-1-i
                        if (second && "CASE" === "replace") j += SIZE
                        out.push({key:j, title:"Result "+j, icon:"folder", rank:j%11, path:"/a/"+j,
                                  active:true, hidden:false, score:j*2, kind:"file", category:"search",
                                  label:"Label "+j, info:[{id:j, count:second && "CASE" === "one" && j===SIZE/2 ? 2 : 1}]})
                    }
                    return out
                }
                Component.onCompleted: { a=list(false); b=list(true); rows.values=a }
                onTurnChanged: rows.values = turn%2 ? b : a
            }"#.replace("SIZE",&n.to_string()).replace("CASE",case));
            let slot = o.ty().slot(dux_engine::Atom::new("turn")).unwrap();
            let mut times = vec![];
            for i in 1..=if case == "replace" || case == "reverse" {
                match n {
                    50 => 9,
                    500 => 3,
                    _ => 1,
                }
            } else {
                11
            } {
                let t = cpu();
                o.set(slot, i);
                times.push(cpu() - t);
            }
            times.sort_unstable();
            println!("cost {n} {case} {} ns", times[times.len() / 2]);
        }
    }
}
#[cfg(unix)]
#[test]
fn atomic_save_follows_relative_links() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let link = dir.path().join("link");
    std::fs::write(&target, "old").unwrap();
    symlink("target", dir.path().join("middle")).unwrap();
    symlink("middle", &link).unwrap();
    let o = qml(&r#"import Quickshell.Io
FileView {
    path: "PATH"
    blockWrites: true
    preload: false
    function save() { setText("new") }
}"#
    .replace("PATH", &in_qml(&link)));
    o.engine().invoke(&o, "save", &[]).unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "new");
    assert_eq!(std::fs::read_link(link).unwrap(), std::path::Path::new("middle"));
}

#[cfg(unix)]
#[test]
fn atomic_save_respects_read_only_files_and_can_retry() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("read-only");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    if std::fs::OpenOptions::new().write(true).open(&path).is_ok() {
        return;
    }
    let o = qml(&r#"import Quickshell.Io
FileView {
    path: "PATH"
    printErrors: false
    blockWrites: true
    blockLoading: true
    property string result: ""
    onSaveFailed: error => result = error + "/" + loaded + "/" + text()
    onSaved: result = "saved"
    function save() { setText("replacement") }
}"#
    .replace("PATH", &in_qml(&path)));
    o.engine().invoke(&o, "save", &[]).unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
    assert_eq!(&*o.get_named("result").unwrap().text(), "3/true/replacement");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    o.engine().invoke(&o, "save", &[]).unwrap().unwrap();
    assert_eq!(&*o.get_named("result").unwrap().text(), "saved");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "replacement");
}

#[test]
fn a_directory_view_notices_a_sibling_being_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("theme");
    let background = dir.path().join("background");
    std::fs::create_dir(&theme).unwrap();
    std::fs::write(&background, "a").unwrap();
    let o = qml(&r#"import Quickshell.Io
        FileView {
            path: "PATH"; preload: false; watchChanges: true
            property int changes: 0
            onFileChanged: changes++
        }"#
    .replace("PATH", &in_qml(&theme)));
    drop(file::atomic_write(&background, b"b").unwrap());
    until(&o, || o.get_named("changes").unwrap().number() > 0.);
    o.destroy();
    o.engine().shut_down();
}
