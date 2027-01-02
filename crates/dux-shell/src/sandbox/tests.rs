//! What a shell and a worker have of each other, without a worker or a shell at the other end.
use super::session::{Hub, Starter};
use super::worker::{Line, Link, Shell};
use super::*;
use dux_engine::{Atom, SigId};
use dux_sandbox::channel::Stream;
use dux_sandbox::host::{Event, Order, RemoteFunction, RemoteTarget, Start, Taken, Wake};
use dux_sandbox::process::{Finished, InputState};
use dux_sandbox::window::{self as wire, Area, Input, Key, WindowEvent, WindowOrder};
use dux_sandbox::worker::{Notice, ProcessOrder, ProcessReport, ProcessRequest, Request};
use dux_scene::{
    Button, ClientBuffers, ClientFrame, ClientGpu, ClientSurface, ClientTold, Clipboard, ClipboardRead, Hold,
    InputEvent, KeyEvent, Modifiers, Point, TouchPhase, WindowRole,
};
use dux_services::ipc::{IpcRegistry, IpcValue, WireTarget};
use dux_services::log::LogConfig;
use fake::{Fake, Glass};
use serde_json::{Value as Json, json};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../tests/fake/mod.rs"]
mod fake;

/// A worker that does what a test says.
#[derive(Default)]
struct Played {
    events: RefCell<Vec<Event>>,
    orders: RefCell<Vec<Order>>,
}
impl Hub for Played {
    fn order(&self, order: Order) {
        self.orders.borrow_mut().push(order)
    }
    fn take(&self) -> Taken {
        Taken { events: self.events.take(), more: false }
    }
}

/// Notes what it is given to show.
#[derive(Default)]
struct Pictures(RefCell<Vec<Rc<Picture>>>);
struct Picture {
    told: Rc<dyn Fn(ClientTold)>,
    shows: Cell<Option<u64>>,
}
impl ClientBuffers for Pictures {
    fn gpu(&self) -> Option<ClientGpu> {
        Some(ClientGpu { node: "/dev/dri/renderD128".into(), ..ClientGpu::default() })
    }
    fn surface(&self, told: Rc<dyn Fn(ClientTold)>) -> Rc<dyn ClientSurface> {
        let picture = Rc::new(Picture { told, shows: Cell::default() });
        self.0.borrow_mut().push(picture.clone());
        picture
    }
}
impl ClientSurface for Picture {
    fn texture(&self) -> u64 {
        1
    }
    fn show(&self, frame: Option<ClientFrame>) {
        self.shows.set(frame.map(|f| f.commit))
    }
}

/// A clipboard whose owner answers when a test says.
#[derive(Default)]
struct Slow(RefCell<Vec<ClipboardRead>>, Cell<bool>);
impl Clipboard for Slow {
    fn formats(&self) -> Vec<String> {
        Vec::new()
    }
    fn data(&self, _: &str) -> Option<Vec<u8>> {
        panic!("waited for the clipboard")
    }
    fn set(&self, _: Vec<(String, Vec<u8>)>) {}
    fn is_news(&self) -> bool {
        self.1.get()
    }
    fn read(&self, _: &str, _: usize, _: Duration, done: ClipboardRead) -> Hold {
        self.0.borrow_mut().push(done);
        Box::new(())
    }
}

type Started = (Rc<Played>, Rc<Start>, Wake);
/// A shell with one `Sandbox`, whose `id` is `sandbox`.
struct Stage {
    root: Obj,
    sandbox: Obj,
    platform: Rc<Fake>,
    started: Rc<RefCell<Vec<Started>>>,
    warnings: Rc<RefCell<Vec<String>>>,
    pictures: Rc<Pictures>,
}
impl Stage {
    fn new(body: &str) -> Self {
        Self::refusing(body, None)
    }
    /// The first worker doesn't start, for this reason.
    fn refusing(body: &str, why: Option<&'static str>) -> Self {
        let stage = Self::loaded(body, why);
        reload(&stage.root, None);
        stage.turn();
        stage
    }
    /// The config before it may still be there.
    fn loaded(body: &str, why: Option<&'static str>) -> Self {
        let why = Cell::new(why);
        let platform = Fake::new(None, None);
        let pictures = Rc::new(Pictures::default());
        platform.pictures.replace(Some(pictures.clone()));
        let started: Rc<RefCell<Vec<Started>>> = Rc::default();
        let warnings: Rc<RefCell<Vec<String>>> = Rc::default();
        let (to, said) = (started.clone(), warnings.clone());
        let options = ShellConfig { env: Env::default(), ..Default::default() };
        let body = format!("import Quickshell.Io\nimport Quickshell.Sandbox\n{body}");
        let root = fake::prepared(&platform, options, &body, move |e| {
            e.on_warning(move |w| said.borrow_mut().push(w.to_string()));
            e.provide(Rc::new(Starter(Box::new(move |start, wake| {
                if let Some(why) = why.take() {
                    return Err(why.into());
                }
                let played = Rc::new(Played::default());
                to.borrow_mut().push((played.clone(), Rc::new(start), wake));
                Ok(played)
            }))));
        });
        let sandbox = root.get_named("sandbox").and_then(|s| s.as_object()).unwrap();
        Self { root, sandbox, platform, started, warnings, pictures }
    }
    fn turn(&self) {
        for _ in 0..6 {
            self.platform.turn();
            self.root.engine().poll();
        }
    }
    fn worker(&self) -> Rc<Played> {
        self.started.borrow().last().unwrap().0.clone()
    }
    /// The worker that runs now did this.
    fn does(&self, events: impl IntoIterator<Item = Event>) {
        let (worker, _, wake) = self.started.borrow().last().cloned().unwrap();
        worker.events.borrow_mut().extend(events);
        wake();
        self.turn();
    }
    fn run(&self, function: &str) {
        self.root.engine().invoke(&self.root, function, &[]).unwrap().unwrap();
    }
    fn surface(&self) -> Obj {
        self.root.get_named("surface").unwrap().as_object().unwrap()
    }
    fn windows(&self, events: impl IntoIterator<Item = WindowEvent>) {
        self.does(events.into_iter().map(Event::Window))
    }
    /// What the worker was told since the last time.
    fn told(&self) -> Vec<String> {
        self.worker().orders.take().iter().map(|o| format!("{o:?}")).collect()
    }
    /// Of that, the input.
    fn given(&self) -> Vec<Input> {
        let input = |order| match order {
            Order::Window(WindowOrder::Input { input, .. }) => Some(input),
            _ => None,
        };
        self.worker().orders.take().into_iter().filter_map(input).collect()
    }
    fn text(&self, name: &str) -> String {
        self.root.get_named(name).unwrap().text().to_string()
    }
    fn set(&self, name: &str, value: impl Into<Value>) {
        set(&self.sandbox, name, value)
    }
    fn is(&self, name: &str) -> String {
        self.sandbox.get_named(name).unwrap().text().to_string()
    }
    fn glass(&self) -> Vec<Rc<Glass>> {
        self.platform.open_windows()
    }
    fn answers(&self) -> Vec<(u64, Result<Json, String>)> {
        let answer = |order| match order {
            Order::Answer { call, result } => Some((call, result)),
            _ => None,
        };
        self.worker().orders.take().into_iter().filter_map(answer).collect()
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        self.root.destroy()
    }
}
fn set(o: &Obj, name: &str, value: impl Into<Value>) {
    o.set(o.ty().slot(Atom::new(name)).unwrap(), value)
}

fn call(call: u64, name: &str) -> Event {
    Event::Call { call, name: name.into(), arguments: json!({ "n": call }) }
}
fn drawn(surface: u64, size: (i32, i32)) -> WindowEvent {
    committed(surface, size, 1)
}
/// Its worker takes the contents off.
fn taken_off(window: u64) -> [WindowEvent; 2] {
    let WindowEvent::Content { surface, mut content } = drawn(window + 100, (0, 0)) else { unreachable!() };
    content.frame = None;
    [WindowEvent::Content { surface, content }, WindowEvent::Mapped { window: Key(window), mapped: false }]
}
fn committed(surface: u64, size: (i32, i32), commit: u64) -> WindowEvent {
    let pixels = wire::Pixels { bytes: Vec::new(), charge: wire::Lease::new(|| {}) };
    let frame = wire::Frame {
        serial: 1,
        size: (size.0 as u32, size.1 as u32),
        format: 0,
        memory: wire::Memory::Pixels { bytes: Arc::new(pixels), damage: None },
    };
    let content = wire::Content {
        commit,
        frame: Some(frame),
        size,
        source: [0., 0., size.0.into(), size.1.into()],
        input: None,
        wants_presented: true,
    };
    WindowEvent::Content { surface: Key(surface), content }
}
fn toplevel(key: u64, name: &str) -> WindowEvent {
    let (window, surface) = (Key(key), Key(key + 100));
    WindowEvent::Toplevel { window, surface, title: name.into(), minimum: (0, 0), maximum: (0, 0) }
}
/// Window `key` with surface `key + 100`, shown inside of the shell by its name.
fn named(key: u64, name: &str) -> Vec<WindowEvent> {
    vec![toplevel(key, name), drawn(key + 100, (40, 30)), WindowEvent::Mapped { window: Key(key), mapped: true }]
}
fn bar() -> wire::Layer {
    wire::Layer {
        screen: Some("DP-1".into()),
        namespace: "test:bar".into(),
        size: (0, 40),
        anchor: 1 | 4 | 8,
        exclusive_zone: 40,
        margins: [0; 4],
        keyboard: 0,
        layer: 2,
    }
}
fn panel(key: u64, layer: wire::Layer) -> Vec<WindowEvent> {
    vec![
        WindowEvent::Layer { window: Key(key), surface: Key(key + 100), layer },
        drawn(key + 100, (800, 40)),
        WindowEvent::Mapped { window: Key(key), mapped: true },
    ]
}
fn popup(key: u64, parent: u64) -> WindowEvent {
    let anchor_rect = Area { x: 5, y: 5, width: 10, height: 10 };
    let placement = wire::Placement { size: (20, 20), anchor_rect, ..Default::default() };
    WindowEvent::Popup { window: Key(key), surface: Key(key + 100), parent: Key(parent), placement }
}
fn press(glass: &Glass, x: f64, y: f64) {
    let (pos, button, modifiers, time_ms) = (Point::new(x, y), Button::LEFT, Modifiers(0), 1);
    glass.handler.input(InputEvent::PointerMove { pos, modifiers, time_ms });
    glass.handler.input(InputEvent::PointerPress { pos, button, modifiers, time_ms });
    glass.handler.input(InputEvent::PointerRelease { pos, button, modifiers, time_ms });
}
fn key(glass: &Glass, key: char, modifiers: u32) {
    for pressed in [true, false] {
        glass.handler.input(InputEvent::Key(KeyEvent {
            pressed,
            key: u32::from(key),
            text: String::new(),
            modifiers: Modifiers(modifiers),
            repeat: false,
            scan_code: 0,
            plain: 0,
            time_ms: 1,
        }));
    }
}

const PLAIN: &str = r#"Scope {
    property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true }
}"#;
const SHOWN: &str = r#"Scope {
    property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true }
    property SandboxSurface surface: item
    property SandboxSurface other: second
    property FloatingWindow window: frame
    property bool hides
    property bool reopens
    function hideOnceFocused() { hides = true }
    function reopenOnceFocused() { hides = reopens = true }
    function switchOnceFocused() { item.activeFocusChanged.connect(() => item.name = "second") }
    function focusOnSize() { item.surfaceSizeChanged.connect(() => item.forceActiveFocus()) }
    FloatingWindow {
        id: frame
        implicitWidth: 300; implicitHeight: 200
        SandboxSurface {
            id: item
            x: 10; y: 20
            name: "main"
            onActiveFocusChanged: if (hides) { frame.visible = false; frame.visible = reopens }
        }
        SandboxSurface { id: second; x: 100; y: 20; name: "other" }
    }
}"#;
const LAYERS: &str = r##"Scope {
    property Sandbox sandbox: Sandbox {
        entry: "/app/shell.qml"; running: true; layerSurfaces: true
        layerMark: Item {
            property bool keyboard
            property bool atBottom
            property var window
        }
    }
}"##;
fn shown() -> Stage {
    shown_as(SHOWN)
}
fn shown_as(body: &str) -> Stage {
    let stage = Stage::new(body);
    for item in ["surface", "other"] {
        let item = stage.root.get_named(item).unwrap().as_object().unwrap();
        set(&item, "sandbox", stage.sandbox.clone());
    }
    stage.turn();
    stage
}

#[test]
fn nothing_of_a_worker_that_was_stopped_reaches_the_next_one() {
    let stage = Stage::new(
        r#"Scope {
            property string heard: ""
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true; context: ({ color: "red" })
                onMessage: (name, data) => heard += name + data.n + " "
                onRequest: request => request.hold()
                onExited: code => heard += "exited " + code
            }
        }"#,
    );
    assert_eq!(stage.started.borrow()[0].1.context, json!({ "color": "red" }));
    assert!(stage.started.borrow()[0].1.gpu.is_some());
    let message = |n: i32| Event::Message { name: "m".into(), data: json!({ "n": n }) };
    stage.does([Event::Started { pid: 77 }, Event::Ready, message(1)]);
    assert_eq!(["processId", "ready", "gpuActive"].map(|n| stage.is(n)), ["77", "true", "true"]);

    // It was on its way when the shell had enough of this worker.
    let (first, _, wake) = stage.started.borrow()[0].clone();
    first.events.borrow_mut().extend([message(2), Event::Ended { code: 1, error: "late".into() }]);
    wake();
    stage.set("running", false);
    assert_eq!(["running", "ready", "processId", "gpuActive"].map(|n| stage.is(n)), ["false", "false", "0", "false"]);
    stage.set("running", true);
    assert_eq!(stage.started.borrow().len(), 2);
    stage.turn();
    wake();
    stage.does([message(3)]);
    assert_eq!(stage.text("heard"), "m1 m3 ");

    stage.does([Event::Ended { code: 3, error: "it crashed".into() }, message(4)]);
    assert_eq!(["running", "error"].map(|n| stage.is(n)), ["false", "it crashed"]);
    assert_eq!(stage.text("heard"), "m1 m3 exited 3");
}

/// Both could write the same folders.
#[test]
fn a_worker_starts_once_the_config_before_is_gone() {
    let body = r#"Scope { property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true } }"#;
    let stage = Stage::loaded(body, None);
    stage.turn();
    assert!(stage.started.borrow().is_empty());
    crate::post_reload(stage.root.engine());
    assert_eq!((stage.started.borrow().len(), stage.is("running")), (1, "true".into()));

    // It was told not to in the meantime.
    let stage = Stage::loaded(body, None);
    stage.set("running", false);
    crate::post_reload(stage.root.engine());
    assert!(stage.started.borrow().is_empty());
}

#[test]
fn a_worker_that_cannot_start_says_why() {
    let stage = Stage::refusing(PLAIN, Some("no bubblewrap"));
    assert_eq!(["running", "error"].map(|n| stage.is(n)), ["false", "no bubblewrap"]);
    assert!(stage.warnings.borrow()[0].contains("Could not start the sandboxed worker: no bubblewrap"));
}

#[test]
fn a_worker_that_starts_at_the_second_try_is_told_once() {
    let body = r#"Scope {
        property string heard: ""
        property Sandbox sandbox: Sandbox {
            entry: "/app/shell.qml"; running: true
            onErrorChanged: { heard += "(" + error + ") "; if (error) running = true }
            onRunningChanged: heard += running + " "
        }
    }"#;
    let stage = Stage::refusing(body, Some("no bubblewrap"));
    assert_eq!(stage.text("heard"), "(no bubblewrap) () true ");
}

#[test]
fn each_call_of_a_worker_is_answered_once() {
    let stage = Stage::new(
        r#"Scope {
            id: root
            property var held: null
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true
                onRequest: request => {
                    if (request.name == "echo") { request.reply(request.args); request.fail("again") }
                    else if (request.name == "denied") request.fail("not allowed")
                    else if (request.name == "later") { request.hold(); root.held = request }
                    else if (request.name == "stops") running = false
                }
            }
        }"#,
    );
    stage.does([call(1, "echo"), call(2, "denied"), call(3, "unknown"), call(4, "later")]);
    let answers = [(1, Ok(json!({ "n": 1 }))), (2, Err("not allowed".into())), (3, Err("not handled".into()))];
    assert_eq!(stage.answers(), answers);

    let held = stage.root.get_named("held").unwrap().as_object().unwrap();
    let reply = || _ = held.engine().invoke(&held, "reply", &["late".into()]);
    reply();
    reply();
    assert_eq!(stage.answers(), [(4, Ok(json!("late")))]);

    // One that it gave up is no longer there to be answered.
    stage.does([call(5, "later"), Event::Answered { call: 5, error: Some("took too long".into()) }]);
    assert!(stage.text("held").is_empty() || stage.text("held") == "null");
    stage.does([call(6, "stops"), call(7, "echo")]);
    assert!(stage.answers().is_empty());
}

#[test]
fn programs_that_the_worker_let_go_count_until_they_end() {
    let stage = Stage::new(
        r#"Scope {
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true; hostProcesses: true
                onRequest: request => request.spawn({ command: ["true"], detached: true, tracked: true })
            }
        }"#,
    );
    stage.does([call(1, "process"), call(2, "process"), call(3, "spawn")]);
    assert_eq!(stage.is("trackedPrograms"), "2");
    assert!(stage.warnings.borrow()[0].contains("Only a `process` request"));
    stage.does([
        Event::Answered { call: 1, error: None },
        Event::Answered { call: 2, error: Some("no such program".into()) },
    ]);
    assert_eq!(stage.is("trackedPrograms"), "1");

    stage.worker().orders.take();
    stage.does((10..80).map(|n| call(n, "process")));
    assert_eq!(stage.is("trackedPrograms"), "64");
    let answers = stage.answers();
    assert_eq!((answers.len(), &answers[0].1), (7, &Err("too many running processes".into())));
    stage.does([Event::TrackedEnded { call: 1 }]);
    assert_eq!(stage.is("trackedPrograms"), "63");
    stage.set("running", false);
    assert_eq!(stage.is("trackedPrograms"), "0");
}

#[test]
fn a_handler_may_answer_a_request_in_the_middle_of_another() {
    let stage = Stage::new(
        r#"Scope {
            property var other: null
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true
                onTrackedProgramsChanged: if (other) { other.reply("now"); other = null }
                onRequest: request => {
                    const command = ["true"]
                    if (request.name != "process") { request.hold(); other = request }
                    else if (request.args.n == 2) request.spawn({ command, detached: true, tracked: true })
                    else request.spawn({ command, get detached() { request.fail("not after all"); return false } })
                }
            }
        }"#,
    );
    stage.does([call(1, "wait"), call(2, "process")]);
    assert_eq!(stage.answers(), [(1, Ok(json!("now")))]);
    stage.does([call(3, "process")]);
    let told = stage.told();
    assert!(
        told.iter().any(|o| o.contains("not after all")) && !told.iter().any(|o| o.starts_with("Spawn")),
        "{told:?}"
    );
}

#[test]
fn a_worker_that_starts_while_another_stops_has_its_own_state() {
    let stage = Stage::new(
        r#"Scope {
            property string pids: ""
            property string heard: ""
            property bool again: true
            property var asked: null
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true
                onProcessIdChanged: pids += processId + " "
                onRunningChanged: heard += running + " "
                onRequest: request => { request.hold(); asked = request }
            }
            property SandboxSurface surface: item
            FloatingWindow {
                SandboxSurface {
                    id: item; name: "main"
                    onMappedChanged: if (!mapped && again) { again = false; heard = asked.pending + " "; sandbox.running = true }
                }
            }
        }"#,
    );
    set(&stage.surface(), "sandbox", stage.sandbox.clone());
    stage.does([Event::Started { pid: 77 }, Event::Ready]);
    stage.windows(named(1, "main"));
    stage.does([call(1, "wait")]);
    stage.does([Event::Ended { code: 1, error: "it crashed".into() }]);
    assert_eq!(stage.text("heard"), "false false true ");
    assert_eq!(stage.started.borrow().len(), 2);
    let state = ["running", "ready", "gpuActive", "processId", "error"].map(|n| stage.is(n));
    assert_eq!(state, ["true", "false", "true", "0", ""]);
    stage.does([Event::Started { pid: 78 }]);
    assert_eq!(stage.text("pids"), "77 0 78 ");
}

#[test]
fn another_worker_starts_once_all_have_heard_of_the_end_of_the_last() {
    let stage = Stage::new(
        r#"Scope {
            property string heard: ""
            property bool watching: false
            property bool runs: watching && sandbox.running
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true
                onReadyChanged: if (!ready) { watching = true; running = true }
                onRunningChanged: heard += running + " "
                onErrorChanged: heard += "(" + error + ") "
                onExited: code => heard += code + " "
            }
        }"#,
    );
    stage.does([Event::Started { pid: 77 }, Event::Ready]);
    set(&stage.root, "heard", "");
    stage.does([Event::Ended { code: 1, error: "it crashed".into() }]);
    assert_eq!(stage.started.borrow().len(), 2);
    assert_eq!(stage.text("heard"), "(it crashed) false 1 () true ");
    assert_eq!(stage.text("runs"), "true");
}

#[test]
fn a_start_that_is_taken_back_while_its_settings_are_read_starts_nothing() {
    let stage = Stage::new(
        r#"Scope {
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"
                property bool changesItsMind: false
                mounts: [{ get source() { if (changesItsMind) running = false; return "/data" }, target: "/data" }]
            }
        }"#,
    );
    set(&stage.sandbox, "changesItsMind", true);
    set(&stage.sandbox, "running", true);
    assert_eq!((stage.started.borrow().len(), stage.is("running")), (0, "false".to_string()));
}

#[test]
fn a_worker_gets_each_context_once() {
    let stage = Stage::new(
        r#"Scope {
            property bool again: false
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true
                onContextChanged: if (again) { again = false; running = false; running = true }
            }
            function restartOnChange() { again = true; sandbox.context = { n: 3 } }
            function restart() { sandbox.context = { n: 1 }; sandbox.running = false; sandbox.running = true }
            function change() { restart(); sandbox.context = { n: 2 } }
        }"#,
    );
    let contexts = || stage.told().into_iter().filter(|o| o.starts_with("Context")).count();
    stage.run("restart");
    stage.turn();
    assert_eq!((stage.started.borrow()[1].1.context.clone(), contexts()), (json!({ "n": 1 }), 0));
    stage.run("change");
    stage.turn();
    assert_eq!(contexts(), 1);
    stage.run("restartOnChange");
    stage.turn();
    assert_eq!((stage.started.borrow().last().unwrap().1.context.clone(), contexts()), (json!({ "n": 3 }), 0));
}

#[test]
fn an_item_whose_size_ends_the_worker_shows_nothing() {
    let stage = shown();
    let (surface, sandbox) = (stage.surface(), stage.sandbox.clone());
    let size = SigId::changed(surface.ty().slot(Atom::new("surfaceSize")).unwrap());
    surface.on(size, move |_, _| set(&sandbox, "running", false));
    stage.windows(named(1, "main"));
    assert_eq!(["mapped", "implicitWidth"].map(|n| surface.get_named(n).unwrap().text().to_string()), ["false", "0"]);
}

#[test]
fn a_surface_between_two_pixels_is_drawn_again_once() {
    let stage = shown();
    stage.windows(named(1, "main"));
    let glass = stage.glass()[0].clone();
    let frames = || {
        let frame = |_: &i32| {
            let drew = glass.handler.frame(std::time::Instant::now()).is_some();
            stage.turn();
            drew
        };
        (0..10).filter(frame).count()
    };
    frames();
    let surface = stage.surface();
    for x in [10.3, 11.6, 12.3] {
        set(&surface, "x", x);
        assert_eq!(frames(), 2, "{x}");
    }
    set(&surface, "opacity", 0.);
    set(&surface, "x", 13.6);
    assert!(frames() <= 2, "it is drawn for ever");
    set(&surface, "opacity", 1.);
    set(&surface, "x", 14.3);
    assert!(frames() <= 2);
}

#[test]
fn each_frame_that_a_worker_waits_for_is_told() {
    let stage = shown();
    stage.windows(named(1, "main"));
    stage.windows([committed(101, (40, 30), 2)]);
    let presented = |commit| {
        stage.told();
        let told = stage.pictures.0.borrow()[0].told.clone();
        told(ClientTold::Presented(commit));
        stage.told().into_iter().filter(|o| o.starts_with("Presented")).count()
    };
    assert_eq!([1, 2, 2].map(presented), [1, 1, 0]);
}

#[test]
fn a_surface_shows_the_window_with_its_name_and_gives_it_the_input_it_gets() {
    let stage = shown();
    stage.windows(named(1, "main"));
    let surface = stage.root.get_named("surface").unwrap().as_object().unwrap();
    let is = |name: &str| surface.get_named(name).unwrap().text().to_string();
    assert_eq!(["mapped", "implicitWidth", "implicitHeight"].map(is), ["true", "40", "30"]);
    assert_eq!(stage.pictures.0.borrow()[0].shows.get(), Some(1));
    (stage.pictures.0.borrow()[0].told)(ClientTold::Presented(1));
    assert!(stage.told().iter().any(|o| o.starts_with("Presented")));

    let glass = stage.glass()[0].clone();
    press(&glass, 200., 150.);
    key(&glass, 'Q', 0);
    assert_eq!(stage.given(), []);
    press(&glass, 15., 30.);
    key(&glass, 'A', 0);
    let given = stage.given();
    assert_eq!(given[0], Input::PointerEnter(5., 10.));
    assert!(given.contains(&Input::KeyboardEnter));
    let keys = |pressed| given.iter().any(|i| matches!(i, Input::Key { key: 30, pressed: p, .. } if *p == pressed));
    assert!(keys(true) && keys(false), "{given:?}");

    // A mask is for whole pixels, and the pointer can be anywhere in one.
    let WindowEvent::Content { surface: of, mut content } = committed(101, (40, 30), 2) else { unreachable!() };
    content.input = Some(vec![Area { x: 0, y: 0, width: 40, height: 30 }].into());
    stage.windows([WindowEvent::Content { surface: of, content }]);
    press(&glass, 200., 150.);
    stage.told();
    press(&glass, 49.75, 49.75);
    assert_eq!(stage.given()[0], Input::PointerEnter(39.75, 29.75));
    // The mouse stands still, and what is under it changes.
    for (width, over) in [(10, Input::PointerLeave), (40, Input::PointerEnter(39.75, 29.75))] {
        let WindowEvent::Content { surface: of, mut content } = committed(101, (40, 30), 2) else { unreachable!() };
        content.input = Some(vec![Area { x: 0, y: 0, width, height: 30 }].into());
        stage.windows([WindowEvent::Content { surface: of, content }]);
        glass.handler.frame(std::time::Instant::now());
        assert!(stage.given().contains(&over), "{width}");
    }

    // With the name of another window it shows that one, and this one hears that it has neither any more.
    stage.windows(named(2, "elsewhere"));
    stage.told();
    set(&surface, "name", "elsewhere");
    assert!(stage.given().contains(&Input::KeyboardLeave));
    stage.windows([WindowEvent::Gone { window: Key(2) }]);
    assert_eq!(is("mapped"), "false");
    assert_eq!(stage.pictures.0.borrow()[1].shows.get(), None, "its worker waits for the buffer");
    set(&surface, "name", "main");
    assert_eq!(is("mapped"), "true");
    stage.set("running", false);
    assert_eq!(is("mapped"), "false");
}

#[test]
fn a_window_without_contents_gets_no_input() {
    let stage = shown();
    stage.windows(named(1, "main"));
    let glass = stage.glass()[0].clone();
    glass.handler.event(dux_scene::WindowEvent::ActiveChanged(true));
    press(&glass, 15., 30.);
    stage.told();
    stage.windows(taken_off(1));
    let given = stage.given();
    assert!(given.contains(&Input::PointerLeave) && given.contains(&Input::KeyboardLeave), "{given:?}");
    press(&glass, 16., 30.);
    key(&glass, 'A', 0);
    assert_eq!(stage.given(), []);
    stage.windows([drawn(101, (40, 30)), WindowEvent::Mapped { window: Key(1), mapped: true }]);
    assert!(stage.given().contains(&Input::KeyboardEnter));

    // Nor does one that the surface shows instead of a window with contents.
    stage.windows(named(2, "empty"));
    stage.windows(taken_off(2));
    stage.told();
    let surface = stage.root.get_named("surface").unwrap().as_object().unwrap();
    let keyboard = |name: &str| {
        set(&surface, "name", name);
        let is_of_it = |i: &Input| matches!(i, Input::KeyboardEnter | Input::KeyboardLeave);
        stage.given().into_iter().filter(is_of_it).collect::<Vec<_>>()
    };
    assert_eq!(keyboard("empty"), [Input::KeyboardLeave]);
    assert_eq!(keyboard("main"), [Input::KeyboardEnter]);
    // Whatever asks for it when the size changes.
    set(&stage.surface(), "focus", false);
    stage.run("focusOnSize");
    stage.told();
    assert_eq!(keyboard("empty"), []);
}

#[test]
fn a_press_is_only_for_the_window_that_was_pressed() {
    let stage = shown();
    stage.windows([named(1, "main"), named(2, "second")].into_iter().flatten());
    stage.run("switchOnceFocused");
    stage.told();
    press(&stage.glass()[0], 15., 30.);
    assert_eq!(stage.surface().get_named("name").unwrap().text().as_ref(), "second");
    let given = stage.given();
    assert!(!given.iter().any(|i| matches!(i, Input::Button { .. })), "{given:?}");
}

#[test]
fn what_is_around_an_item_that_shows_nothing_gets_the_input() {
    let handler = "id: item\n Keys.onEscapePressed: {}";
    let stage = shown_as(
        &SHOWN
            .replace("id: item", handler)
            .replace("property bool hides", "property string heard\nproperty bool hides")
            .replace(
                "        SandboxSurface {\n            id: item",
                "        MouseArea {
                    anchors.fill: parent; hoverEnabled: true
                    onEntered: heard += \"enter \"; onExited: heard += \"leave \"
                }
                Item { Keys.onPressed: heard += \"key \"; focus: true
                SandboxSurface {\n            id: item",
            )
            .replace("reopens }\n        }", "reopens }\n        } }"),
    );
    let glass = stage.glass()[0].clone();
    glass.handler.event(dux_scene::WindowEvent::ActiveChanged(true));
    let (pos, modifiers, time_ms) = (Point::new(15., 30.), Modifiers(0), 1);
    glass.handler.input(InputEvent::PointerMove { pos, modifiers, time_ms });
    let heard = || {
        glass.handler.frame(std::time::Instant::now());
        let heard = stage.text("heard");
        set(&stage.root, "heard", "");
        heard
    };
    assert_eq!(heard(), "enter ");
    stage.windows(named(1, "main"));
    assert_eq!(heard(), "leave ");
    assert!(stage.given().iter().any(|i| matches!(i, Input::PointerEnter(..))));
    press(&glass, 15., 30.);
    key(&glass, 'A', 0);
    assert_eq!(heard(), "");
    set(&stage.surface(), "visible", false);
    stage.given();
    key(&glass, 'A', 0);
    assert!(heard().contains("key"));
    assert_eq!(stage.given(), []);
}

#[test]
fn a_window_has_the_pointer_only_while_the_mouse_is_over_it_or_a_button_is_down() {
    let (modifiers, button, time_ms) = (Modifiers(0), Button::LEFT, 1);
    let (inside, outside) = (Point::new(15., 30.), Point::new(200., 150.));
    let to = |pos| InputEvent::PointerMove { pos, modifiers, time_ms };
    let down = |pos| InputEvent::PointerPress { pos, button, modifiers, time_ms };
    let up = |pos| InputEvent::PointerRelease { pos, button, modifiers, time_ms };
    let finger = |phase| InputEvent::Touch { id: 0, phase, pos: inside, pressure: 1., time_ms };
    let (held, left) = (["enter", "down"].as_slice(), ["enter", "down", "up", "leave"].as_slice());
    // With an "up" it would be a click.
    let taken = ["enter", "down", "leave"].as_slice();
    let cases = [
        ("a click", vec![to(inside), down(inside), up(inside)], ["enter", "down", "up"].as_slice()),
        ("held outside", vec![to(inside), down(inside), to(outside)], held),
        ("let go outside", vec![to(inside), down(inside), to(outside), up(outside)], left),
        ("taken away outside", vec![to(inside), down(inside), to(outside), InputEvent::PointerCancel], taken),
        ("taken away inside", vec![to(inside), down(inside), InputEvent::PointerCancel], taken),
        ("a finger that is down", vec![finger(TouchPhase::Begin), InputEvent::TouchFrame], held),
        (
            "a tap",
            vec![finger(TouchPhase::Begin), InputEvent::TouchFrame, finger(TouchPhase::End), InputEvent::TouchFrame],
            left,
        ),
        (
            "a finger that is taken away",
            vec![finger(TouchPhase::Begin), InputEvent::TouchFrame, finger(TouchPhase::Cancel), InputEvent::TouchFrame],
            taken,
        ),
    ];
    let heard = |stage: &Stage| {
        let word = |input| match input {
            Input::Button { pressed, .. } => Some(if pressed { "down" } else { "up" }),
            Input::PointerEnter(..) => Some("enter"),
            Input::PointerLeave => Some("leave"),
            _ => None,
        };
        stage.given().into_iter().filter_map(word).collect::<Vec<_>>()
    };
    for (what, events, expected) in cases {
        let stage = shown();
        stage.windows(named(1, "main"));
        let glass = stage.glass()[0].clone();
        events.into_iter().for_each(|e| _ = glass.handler.input(e));
        assert_eq!(heard(&stage), expected, "{what}");
        if expected == held {
            // The shell's window goes while it is down.
            set(&stage.root.get_named("window").unwrap().as_object().unwrap(), "visible", false);
            stage.turn();
            assert_eq!(heard(&stage), ["leave"], "{what}, and hidden");
            let frame = || InputEvent::TouchFrame;
            let on = if what.contains("finger") {
                vec![finger(TouchPhase::Update), frame(), finger(TouchPhase::End), frame()]
            } else {
                vec![to(inside), up(inside)]
            };
            on.into_iter().for_each(|e| _ = glass.handler.input(e));
            assert!(heard(&stage).is_empty(), "{what}, and moved while hidden");
        }
    }

    // The shell never hears that it was let go while its window was away.
    let right = |pos| {
        let (button, before) = (Button::RIGHT, to(pos));
        let down = InputEvent::PointerPress { pos, button, modifiers, time_ms };
        [before, down, InputEvent::PointerRelease { pos, button, modifiers, time_ms }]
    };
    let other =
        |phase| [InputEvent::Touch { id: 1, phase, pos: inside, pressure: 1., time_ms }, InputEvent::TouchFrame];
    let touched = [other(TouchPhase::Begin), other(TouchPhase::End)].concat();
    let clicked = ["enter", "down", "up"].as_slice();
    for (what, begins, first, then, expected) in [
        ("the mouse", vec![to(inside), down(inside)], "", right(inside).to_vec(), clicked),
        ("hidden by its press", vec![to(inside), down(inside)], "hideOnceFocused", right(inside).to_vec(), clicked),
        (
            "opened again by its press",
            vec![to(inside), down(inside)],
            "reopenOnceFocused",
            right(inside).to_vec(),
            clicked,
        ),
        ("a finger", vec![finger(TouchPhase::Begin), InputEvent::TouchFrame], "", touched, left),
    ] {
        let stage = shown();
        stage.windows(named(1, "main"));
        if !first.is_empty() {
            stage.run(first);
        }
        let give = |events: Vec<InputEvent>| {
            let glass = stage.glass().last().unwrap().clone();
            events.into_iter().for_each(|e| _ = glass.handler.input(e));
        };
        give(begins);
        let window = stage.root.get_named("window").unwrap().as_object().unwrap();
        for visible in [false, true] {
            if first != "reopenOnceFocused" {
                set(&window, "visible", visible);
            }
            stage.turn();
        }
        set(&stage.root, "hides", false);
        stage.given();
        press(stage.glass().last().unwrap(), outside.x, outside.y);
        assert!(!heard(&stage).contains(&"down"), "{what}: a click on something of the shell's");
        give(then);
        assert_eq!(heard(&stage), expected, "{what}: the next one here");
        press(stage.glass().last().unwrap(), outside.x, outside.y);
        assert!(!heard(&stage).contains(&"down"), "{what}: another on something of the shell's");
    }

    let stage = shown();
    stage.windows(named(1, "main").into_iter().chain(named(2, "next")));
    let glass = stage.glass()[0].clone();
    let drag = |e| _ = glass.handler.input(e);
    [to(inside), down(inside)].into_iter().for_each(drag);
    set(&stage.surface(), "name", "next");
    stage.given();
    drag(to(Point::new(16., 31.)));
    assert!(heard(&stage).is_empty(), "it was pressed in another window");

    // The mouse rests where the finger taps.
    for end in [TouchPhase::End, TouchPhase::Cancel] {
        let stage = shown();
        stage.windows(named(1, "main"));
        let glass = stage.glass()[0].clone();
        let tap = [finger(TouchPhase::Begin), InputEvent::TouchFrame, finger(end), InputEvent::TouchFrame];
        [to(Point::new(12., 22.))].into_iter().chain(tap).for_each(|e| _ = glass.handler.input(e));
        let expected = if end == TouchPhase::End { left } else { taken };
        assert_eq!(heard(&stage), expected, "a tap beside the mouse, {end:?}");
    }

    let handler = "id: item\n Item { width: 40; height: 30; HoverHandler { onHoveredChanged: frame.visible = false } }";
    let stage = shown_as(&SHOWN.replace("id: item", handler));
    stage.windows(named(1, "main"));
    stage.glass()[0].handler.input(to(inside));
    assert!(heard(&stage).is_empty(), "hidden by what heard of the mouse first");

    let stage = shown();
    stage.windows(named(1, "main"));
    stage.run("hideOnceFocused");
    press(&stage.glass()[0], 15., 30.);
    assert_eq!(heard(&stage), ["enter", "leave"], "hidden by the press");
}

#[test]
fn a_window_is_as_large_as_the_item_that_fills_with_it() {
    let stage = shown();
    let surface = stage.root.get_named("surface").unwrap().as_object().unwrap();
    for (name, value) in [("width", 200), ("height", 90)] {
        set(&surface, name, value);
    }
    set(&surface, "fill", true);
    // It is told before it has drawn anything.
    stage.windows([toplevel(1, "main")]);
    let sizes = || stage.told().into_iter().filter(|o| o.contains("Resize")).collect::<Vec<_>>();
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: Some((200, 90)) })"]);
    set(&surface, "width", 210);
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: Some((210, 90)) })"]);
    // Hidden, it waits with all but the last.
    set(&surface, "visible", false);
    (220..260).for_each(|width| set(&surface, "width", width));
    assert!(sizes().is_empty());
    set(&surface, "visible", true);
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: Some((259, 90)) })"]);
    set(&surface, "fill", false);
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: None })"]);
    // The worker waits for an answer with a window that nothing here shows, too.
    stage.windows([toplevel(2, "nobody's"), toplevel(3, "other")]);
    let free = [2, 3].map(|n| format!("Window(Resize {{ window: Key({n}), size: None }})"));
    assert_eq!(sizes(), free);
}

#[test]
fn a_window_in_two_items_is_as_large_as_one_that_shows() {
    let stage = shown();
    let item = |name: &str| stage.root.get_named(name).unwrap().as_object().unwrap();
    let (one, two) = (item("surface"), item("other"));
    for (item, width) in [(&one, 200), (&two, 400)] {
        set(item, "width", width);
        set(item, "height", 90);
        set(item, "name", "main");
        set(item, "fill", true);
    }
    stage.windows([toplevel(1, "main")]);
    let last = || {
        let told = stage.told().into_iter().rfind(|o| o.contains("Resize"));
        told.map(|o| o.split_once("size: ").unwrap().1.to_owned())
    };
    last();
    set(&two, "visible", false);
    assert_eq!(last().unwrap(), "Some((200, 90)) })");
    set(&two, "width", 0);
    set(&two, "visible", true);
    assert_eq!(last(), None);
    set(&two, "width", 400);
    assert_eq!(last().unwrap(), "Some((400, 90)) })");
    set(&two, "width", 0);
    assert_eq!(last().unwrap(), "Some((200, 90)) })");
    set(&two, "width", 400);
    assert_eq!(last().unwrap(), "Some((400, 90)) })");
    set(&one, "visible", false);
    assert_eq!(last(), None);
    // The one that is left decides, though nobody sees it yet.
    two.destroy_later();
    stage.turn();
    assert_eq!(last().unwrap(), "Some((200, 90)) })");
}

#[test]
fn a_hidden_item_gives_no_size_to_a_window_that_another_shows_as_it_is() {
    let stage = shown();
    let item = |name: &str| stage.root.get_named(name).unwrap().as_object().unwrap();
    let (one, two) = (item("surface"), item("other"));
    for (name, value) in [("width", 200), ("height", 90)] {
        set(&one, name, value);
    }
    set(&one, "fill", true);
    set(&two, "visible", false);
    set(&two, "name", "main");
    stage.windows([toplevel(1, "main")]);
    let sizes = || stage.told().into_iter().filter(|o| o.contains("Resize")).collect::<Vec<_>>();
    let free = ["Window(Resize { window: Key(1), size: None })"];
    sizes();
    set(&one, "visible", false);
    assert!(sizes().is_empty());
    set(&two, "visible", true);
    assert_eq!(sizes(), free);
    set(&one, "width", 210);
    assert!(sizes().is_empty());
    set(&one, "visible", true);
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: Some((210, 90)) })"]);
    set(&one, "visible", false);
    assert_eq!(sizes(), free);
}

#[test]
fn a_hidden_item_gives_no_size_to_one_that_is_as_high_as_its_window() {
    let stage = shown();
    let item = |name: &str| stage.root.get_named(name).unwrap().as_object().unwrap();
    let (one, two) = (item("surface"), item("other"));
    for (item, name, value) in [(&one, "width", 200), (&one, "height", 90), (&two, "width", 400)] {
        set(item, name, value);
    }
    set(&one, "fill", true);
    set(&two, "fill", true);
    set(&one, "visible", false);
    set(&two, "name", "main");
    stage.windows([toplevel(1, "main")]);
    let sizes = || stage.told().into_iter().filter(|o| o.contains("Resize")).collect::<Vec<_>>();
    assert!(sizes().last().unwrap().ends_with("size: None })"));
    stage.windows([drawn(101, (300, 28)), WindowEvent::Mapped { window: Key(1), mapped: true }]);
    assert_eq!(sizes(), ["Window(Resize { window: Key(1), size: Some((400, 28)) })"]);
}

#[test]
fn a_window_on_two_screens_is_drawn_for_the_sharper_one() {
    let stage = shown_as(
        r#"Scope {
            property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true }
            property SandboxSurface surface: one
            property SandboxSurface other: two
            FloatingWindow { SandboxSurface { id: one; name: "main" } }
            FloatingWindow { SandboxSurface { id: two; name: "main" } }
        }"#,
    );
    stage.windows([toplevel(1, "main")]);
    let last = || {
        let told = stage.told().into_iter().rfind(|o| o.contains("Scale"));
        told.map(|o| o.split_once("scale: ").unwrap().1.to_owned())
    };
    stage.glass()[1].tell(dux_scene::WindowEvent::ScaleChanged(2.));
    stage.glass()[0].tell(dux_scene::WindowEvent::ScaleChanged(1.25));
    assert_eq!(last().unwrap(), "2.0 })");
    let other = stage.root.get_named("other").unwrap().as_object().unwrap();
    set(&other, "visible", false);
    assert_eq!(last().unwrap(), "1.25 })");
    set(&other, "visible", true);
    assert_eq!(last().unwrap(), "2.0 })");
    set(&other, "name", "");
    assert_eq!(last().unwrap(), "1.25 })");

    // It hears of the screen that goes with the scale.
    stage.platform.screens.borrow_mut().push(2);
    stage.glass()[0].tell(dux_scene::WindowEvent::ScreenChanged(Some(2)));
    set(&other, "name", "main");
    let entered = |screen| format!("Window(Entered {{ surface: Key(101), screen: Some(\"{screen}\") }})");
    assert!(stage.told().contains(&entered("DP-1")));
    stage.glass()[0].tell(dux_scene::WindowEvent::ScaleChanged(3.));
    assert!(stage.told().contains(&entered("DP-2")));
}

#[test]
fn a_popup_moves_on_when_the_item_it_is_on_shows_another_window() {
    let stage = shown_as(
        r#"Scope {
            property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true }
            property SandboxSurface surface: one
            property SandboxSurface other: two
            FloatingWindow { SandboxSurface { id: one; name: "main" } }
            FloatingWindow { id: second; Item { id: place } SandboxSurface { id: two; name: "main" } }
            function move() { one.parent = place }
        }"#,
    );
    stage.windows(named(1, "main"));
    let shows = [drawn(102, (20, 20)), WindowEvent::Mapped { window: Key(2), mapped: true }];
    stage.windows([popup(2, 1)].into_iter().chain(shows));
    // Which of the two windows each popup is on.
    let parents = || {
        let all = stage.glass();
        let at = |parent: &Rc<dyn dux_scene::Window>| {
            all.iter().position(|g| std::ptr::addr_eq(Rc::as_ptr(g), Rc::as_ptr(parent)))
        };
        let of = |glass: &Rc<Glass>| match &glass.spec.role {
            WindowRole::Popup { parent, .. } => at(parent),
            _ => None,
        };
        all.iter().filter_map(of).collect::<Vec<_>>()
    };
    assert_eq!(parents(), [0]);
    let close = "Window(Close { window: Key(2) })".to_owned();
    stage.told();
    set(&stage.surface(), "name", "");
    stage.turn();
    assert_eq!(parents(), [1]);
    assert!(!stage.told().contains(&close));

    // Back on the first, which then goes into the other window.
    let other = stage.root.get_named("other").unwrap().as_object().unwrap();
    set(&stage.surface(), "name", "main");
    set(&other, "name", "");
    stage.turn();
    assert_eq!(parents(), [0]);
    stage.told();
    stage.run("move");
    assert!(stage.told().contains(&close));
}

#[test]
fn a_paste_key_waits_for_the_clipboard_and_what_follows_for_the_key() {
    const CONTROL: u32 = 0x0400_0000;
    let stage = shown();
    let clipboard = Rc::new(Slow::default());
    stage.platform.clipboard.replace(Some(clipboard.clone()));
    stage.windows(named(1, "main"));
    let glass = stage.glass()[0].clone();
    press(&glass, 15., 30.);
    key(&glass, 'V', 0);
    assert!(clipboard.0.borrow().is_empty());
    stage.given();

    key(&glass, 'V', CONTROL);
    key(&glass, 'B', 0);
    assert_eq!(stage.given(), []);
    let host = stage.root.engine().provided::<dux_quick::host::Host>().unwrap();
    host.tell(&dux_scene::AppEvent::ClipboardChanged);
    assert!(stage.told().is_empty(), "it was of what was there before");
    let done = clipboard.0.borrow_mut().remove(0);
    std::thread::spawn(move || done(Some(b"secret".to_vec()))).join().unwrap();
    stage.turn();
    let given = stage.given();
    let pasted = |i: &Input| matches!(i, Input::Key { pastes: Some(text), .. } if **text == *"secret");
    assert!(pasted(&given[0]) && given.len() == 4 && !given[1..].iter().any(pasted), "{given:?}");

    // The word of what it pastes is still on its way, so the worker hears that first.
    clipboard.1.set(true);
    key(&glass, 'V', CONTROL);
    clipboard.1.set(false);
    clipboard.0.borrow_mut().remove(0)(Some(b"secret".to_vec()));
    stage.turn();
    let told = stage.told();
    let at = |what: &str| told.iter().position(|order| order.contains(what));
    assert!(at("ClipboardChanged").unwrap() < at("secret").unwrap(), "{told:?}");

    // The focus went elsewhere before the text came.
    key(&glass, 'V', CONTROL);
    let surface = stage.root.get_named("surface").unwrap().as_object().unwrap();
    set(&surface, "focus", false);
    clipboard.0.borrow_mut().remove(0)(Some(b"secret".to_vec()));
    stage.turn();
    let given = stage.given();
    assert_eq!(given.last(), Some(&Input::KeyboardLeave));
    assert!(!given.iter().any(pasted));

    // Also if the text of a later key was there already.
    set(&surface, "focus", true);
    key(&glass, 'V', CONTROL);
    key(&glass, 'V', CONTROL);
    clipboard.0.borrow_mut().remove(1)(Some(b"secret".to_vec()));
    stage.turn();
    set(&surface, "focus", false);
    assert!(!stage.given().iter().any(pasted));

    // Of a clipboard without a text, the worker hears that it is empty.
    set(&surface, "focus", true);
    key(&glass, 'V', CONTROL);
    let read = clipboard.0.borrow_mut().pop().unwrap();
    read(None);
    stage.turn();
    let empty = |i: &Input| matches!(i, Input::Key { pastes: Some(text), .. } if text.is_empty());
    assert!(stage.given().iter().any(empty));
}

#[test]
fn panels_of_a_worker_stand_where_they_may_with_the_shells_mark_on_them() {
    let stage = Stage::new(LAYERS);
    assert_eq!(stage.started.borrow()[0].1.screens[0].name, "DP-1");
    let card = wire::Layer { anchor: 2, margins: [0, 0, 5000, 0], size: (5000, 100), keyboard: 1, ..bar() };
    stage.windows(panel(1, bar()));
    // Without its size it can't draw. The contents can come into the window before it is on the screen, or after.
    let sized = || stage.told().iter().any(|o| o.starts_with("Window(LayerSize { window: Key(1), "));
    assert!(sized());
    stage.glass()[0].tell(dux_scene::WindowEvent::Shown);
    assert!(sized());
    stage.windows(panel(2, wire::Layer { exclusive_zone: 5000, ..card.clone() }));
    let glass = stage.glass();
    let layers: Vec<_> = glass.iter().map(|g| g.layer.borrow().clone().unwrap()).collect();
    assert_eq!((glass.len(), layers[0].namespace.as_str(), layers[0].exclusive_zone), (2, "test:bar", 40));
    // All zones together have a quarter of the screen's 600.
    assert_eq!((layers[1].exclusive_zone, layers[1].keyboard), (0, 1));
    assert_eq!(layers[1].margins.bottom, 460.);

    let marks = || -> Vec<[String; 2]> {
        let session = system::session(&stage.sandbox).unwrap();
        let marks: Vec<_> = session.marks.borrow().iter().filter_map(there).collect();
        marks.iter().map(|m| ["keyboard", "atBottom"].map(|n| m.get_named(n).unwrap().text().to_string())).collect()
    };
    assert_eq!(marks(), [["true", "false"], ["true", "true"]]);
    stage.windows([WindowEvent::LayerChanged { window: Key(2), layer: wire::Layer { keyboard: 0, ..card } }]);
    assert_eq!(marks()[0][0], "false");

    // Eight at most.
    stage.told();
    for key in 3..10 {
        stage.windows(panel(key, bar()));
    }
    assert_eq!(stage.glass().len(), 8);
    assert!(stage.told().contains(&"Window(Close { window: Key(9) })".to_owned()));
    stage.set("running", false);
    stage.turn();
    assert!(stage.glass().is_empty());
}

#[test]
fn a_panel_that_can_not_be_shown_is_closed() {
    let stage = Stage::new(LAYERS);
    stage.platform.has_no_layers.set(true);
    stage.windows(panel(1, bar()));
    assert!(stage.told().contains(&"Window(Close { window: Key(1) })".to_owned()));
}

#[test]
fn a_panel_that_names_no_screen_hears_which_it_is_on() {
    let stage = Stage::new(LAYERS);
    stage.platform.screens.borrow_mut().push(2);
    stage.windows(panel(1, wire::Layer { screen: None, ..bar() }));
    stage.told();
    stage.glass()[0].tell(dux_scene::WindowEvent::ScreenChanged(Some(2)));
    let entered = "Window(Entered { surface: Key(101), screen: Some(\"DP-2\") })";
    assert!(stage.told().contains(&entered.to_owned()));
}

#[test]
fn hidden_windows_get_no_input_and_open_no_popups() {
    let stage = Stage::new(LAYERS);
    stage.windows(panel(1, wire::Layer { keyboard: 1, ..bar() }));
    let popup =
        |key| [popup(key, 1), drawn(key + 100, (20, 20)), WindowEvent::Mapped { window: Key(key), mapped: true }];
    stage.windows(popup(2));
    assert_eq!(stage.glass().len(), 2);
    stage.told();
    stage.set("windowsHidden", true);
    let bar = stage.glass()[0].clone();
    assert_eq!((bar.region.borrow().clone(), bar.keyboard.get()), (Some(Vec::new()), 0));
    assert!(stage.told().contains(&"Window(Close { window: Key(2) })".to_owned()));
    stage.windows(popup(3));
    assert!(stage.glass().iter().skip(1).all(|g| g.asked.borrow().last().is_some_and(|a| a == "hide")));
    stage.set("windowsHidden", false);
    stage.turn();
    assert_eq!((bar.region.borrow().clone(), bar.keyboard.get()), (None, 1));
}

/// As a tab of a window that shows another one.
#[test]
fn a_popup_goes_with_the_item_that_its_window_is_in() {
    let stage = shown();
    stage.windows(named(1, "main"));
    let drawn = [drawn(102, (20, 20)), WindowEvent::Mapped { window: Key(2), mapped: true }];
    stage.windows([popup(2, 1)].into_iter().chain(drawn));
    assert_eq!(stage.glass().len(), 2);
    stage.told();
    set(&stage.surface(), "visible", false);
    stage.turn();
    assert!(stage.told().contains(&"Window(Close { window: Key(2) })".to_owned()));
    assert!(stage.glass()[1..].iter().all(|g| g.asked.borrow().last().is_some_and(|a| a == "hide")));
}

#[test]
fn a_popup_that_its_worker_took_off_can_come_back() {
    let stage = shown();
    stage.windows(named(1, "main"));
    let shows = || [drawn(102, (20, 20)), WindowEvent::Mapped { window: Key(2), mapped: true }];
    stage.windows([popup(2, 1)].into_iter().chain(shows()));
    stage.told();
    stage.windows(taken_off(2));
    assert!(!stage.told().contains(&"Window(Close { window: Key(2) })".to_owned()));
    stage.windows(shows());
    assert!(stage.glass().last().unwrap().asked.borrow().last().is_none_or(|a| a != "hide"));
}

#[test]
fn a_popup_that_answers_a_press_goes_with_the_item_that_was_pressed() {
    for how in ["name", "destroy"] {
        a_pressed_item_goes(how);
    }
}
fn a_pressed_item_goes(how: &str) {
    let stage = shown();
    set(&stage.root.get_named("other").unwrap().as_object().unwrap(), "name", "main");
    stage.windows(named(1, "main"));
    press(&stage.glass()[0], 15., 30.);
    let press_of = |i: &Input| if let Input::Button { pressed: true, press, .. } = i { Some(*press) } else { None };
    let number = stage.given().iter().find_map(press_of);
    stage.windows([
        popup(2, 1),
        WindowEvent::PopupGrab { window: Key(2), press: number },
        drawn(102, (20, 20)),
        WindowEvent::Mapped { window: Key(2), mapped: true },
    ]);
    assert_eq!(stage.glass().len(), 2);
    if how == "destroy" {
        stage.surface().destroy()
    } else {
        set(&stage.surface(), "name", "")
    }
    stage.turn();
    assert!(stage.told().contains(&"Window(Close { window: Key(2) })".to_owned()), "{how}");
    assert_eq!(stage.glass().len(), 1, "{how}");
}

#[test]
fn what_is_drawn_on_a_popup_can_change_the_window_the_item_shows() {
    let stage = shown_as(
        &SHOWN
            .replace("running: true }", "running: true; layerSurfaces: true; layerMark: mark }")
            .replace("property bool hides", "property bool moves\nproperty bool hides")
            .replace(
                "    FloatingWindow {\n        id: frame",
                "    Component { id: mark; Item { Component.onCompleted: if (moves) item.name = \"third\" } }
                FloatingWindow {\n        id: frame",
            ),
    );
    let item = |name: &str| stage.root.get_named(name).unwrap().as_object().unwrap();
    set(&item("other"), "name", "main");
    stage.windows([named(1, "main"), named(3, "second"), named(4, "third")].into_iter().flatten());
    press(&stage.glass()[0], 15., 30.);
    stage.windows([popup(2, 1), drawn(102, (20, 20)), WindowEvent::Mapped { window: Key(2), mapped: true }]);
    set(&stage.root, "moves", true);
    set(&item("surface"), "name", "second");
    stage.turn();
    assert_eq!(&*item("surface").get_named("name").unwrap().text(), "third");
    stage.told();
    press(&stage.glass()[0], 16., 30.);
    let entered = stage.told().into_iter().find(|o| o.contains("PointerEnter")).unwrap();
    assert!(entered.contains("Key(104)"), "{entered}");
}

#[test]
fn an_item_that_is_shown_again_as_its_popup_closes_keeps_its_size() {
    let shows = "Component { id: mark; Item { property var popup: parent.children[0]
        Connections { target: popup; function onMappedChanged() { item.visible = true } } } }";
    let stage =
        shown_as(&SHOWN.replace("running: true }", "running: true; layerSurfaces: true; layerMark: mark }").replace(
            "    FloatingWindow {\n        id: frame",
            &format!("{shows}\nFloatingWindow {{\n        id: frame"),
        ));
    let (one, two) = (stage.surface(), stage.root.get_named("other").unwrap().as_object().unwrap());
    for (name, value) in [("width", 200), ("height", 90)] {
        set(&one, name, value);
    }
    set(&one, "fill", true);
    stage.windows(named(1, "main"));
    press(&stage.glass()[0], 15., 30.);
    stage.windows([popup(2, 1), drawn(102, (20, 20)), WindowEvent::Mapped { window: Key(2), mapped: true }]);
    set(&two, "name", "main");
    stage.told();
    set(&one, "visible", false);
    assert!(one.get_named("visible").unwrap().same(&true.into()));
    let size = stage.told().into_iter().rfind(|o| o.contains("Resize"));
    assert!(size.is_none_or(|last| last.contains("Some((200, 90))")));
}

#[test]
fn a_popup_takes_the_keyboard_only_for_the_last_press_there_was() {
    for is_last in [true, false] {
        let stage = shown();
        stage.platform.press.set(Some(7));
        stage.windows(named(1, "main"));
        let glass = stage.glass()[0].clone();
        press(&glass, 15., 30.);
        let press_of = |i: &Input| if let Input::Button { pressed: true, press, .. } = i { Some(*press) } else { None };
        let number = stage.given().iter().find_map(press_of);
        if !is_last {
            press(&glass, 200., 150.);
        }
        stage.windows([
            popup(2, 1),
            WindowEvent::PopupGrab { window: Key(2), press: number },
            drawn(102, (20, 20)),
            WindowEvent::Mapped { window: Key(2), mapped: true },
        ]);
        let grab = || stage.glass().last().unwrap().grab.get();
        assert_eq!(grab(), if is_last { (true, Some(7)) } else { (false, None) });
        // Shown a second time it answers no press.
        stage.windows(taken_off(2));
        stage.windows([
            WindowEvent::PopupGrab { window: Key(2), press: None },
            drawn(102, (20, 20)),
            WindowEvent::Mapped { window: Key(2), mapped: true },
        ]);
        assert_eq!(grab(), (false, None));
    }
}

#[test]
fn a_panel_that_was_hidden_has_the_keyboard_only_while_it_shows() {
    let stage = Stage::new(
        r#"Scope {
            property Sandbox sandbox: Sandbox { entry: "/app/shell.qml"; running: true }
            property PanelWindow first: a
            property PanelWindow second: b
            property SandboxSurface one: inA
            property SandboxSurface other: inB
            PanelWindow {
                id: a
                implicitWidth: 300; implicitHeight: 200
                SandboxSurface { id: inA; name: "main"; focus: true }
            }
            PanelWindow {
                id: b
                visible: false
                implicitWidth: 300; implicitHeight: 200
                SandboxSurface { id: inB; name: "other"; focus: true }
            }
        }"#,
    );
    let object = |name: &str| stage.root.get_named(name).unwrap().as_object().unwrap();
    ["one", "other"].iter().for_each(|item| set(&object(item), "sandbox", stage.sandbox.clone()));
    stage.windows(named(1, "main").into_iter().chain(named(2, "other")));
    let show = |panel: &str, on: bool| {
        set(&object(panel), "visible", on);
        stage.turn();
        if on {
            let glass = stage.glass()[usize::from(panel == "second")].clone();
            glass.handler.event(dux_scene::WindowEvent::ActiveChanged(true));
            stage.turn();
        }
    };
    // Which window the keyboard and keys went to.
    let went = || {
        let order = |order| match order {
            Order::Window(WindowOrder::Input { surface, input }) => match input {
                Input::KeyboardEnter => Some((surface.0, "enter")),
                Input::KeyboardLeave => Some((surface.0, "leave")),
                Input::Key { pressed: true, .. } => Some((surface.0, "key")),
                _ => None,
            },
            _ => None,
        };
        stage.worker().orders.take().into_iter().filter_map(order).collect::<Vec<_>>()
    };
    show("first", false);
    show("first", true);
    went();
    show("first", false);
    assert_eq!(went(), [(101, "leave")]);
    show("second", true);
    assert_eq!(went(), [(102, "enter")]);
    show("second", false);
    show("first", true);
    key(&stage.glass()[0], 'A', 0);
    assert_eq!(went(), [(102, "leave"), (101, "enter"), (101, "key")]);
}

#[test]
fn a_window_has_the_keyboard_again_once_its_popup_is_gone() {
    let stage = shown();
    stage.platform.press.set(Some(7));
    stage.windows(named(1, "main"));
    let glass = stage.glass()[0].clone();
    glass.handler.event(dux_scene::WindowEvent::ActiveChanged(true));
    press(&glass, 15., 30.);
    let press_of = |i: &Input| if let Input::Button { pressed: true, press, .. } = i { Some(*press) } else { None };
    let number = stage.given().iter().find_map(press_of);
    stage.windows([
        popup(2, 1),
        WindowEvent::PopupGrab { window: Key(2), press: number },
        drawn(102, (20, 20)),
        WindowEvent::Mapped { window: Key(2), mapped: true },
    ]);
    let over = stage.glass().last().unwrap().clone();
    over.handler.event(dux_scene::WindowEvent::ActiveChanged(true));
    assert!(stage.given().contains(&Input::KeyboardEnter));
    for is_active in [false, true] {
        glass.handler.event(dux_scene::WindowEvent::ActiveChanged(is_active));
        stage.turn();
    }
    assert_eq!(stage.given(), []);
    over.handler.event(dux_scene::WindowEvent::ActiveChanged(false));
    stage.windows([WindowEvent::Gone { window: Key(2) }]);
    key(&glass, 'A', 0);
    let given = stage.given();
    let keyboard: Vec<_> = given.iter().filter(|i| matches!(i, Input::KeyboardEnter | Input::KeyboardLeave)).collect();
    assert_eq!(keyboard, [&Input::KeyboardLeave, &Input::KeyboardEnter], "{given:?}");
}

#[test]
fn a_window_among_the_users_own_is_in_none_of_the_items() {
    let stage = shown();
    stage.set("running", false);
    set(&stage.sandbox, "layerSurfaces", true);
    stage.set("running", true);
    let mut events = named(1, "main");
    events.insert(1, WindowEvent::Floating { window: Key(1) });
    stage.windows(events);
    let surface = stage.root.get_named("surface").unwrap().as_object().unwrap();
    assert_eq!(&*surface.get_named("mapped").unwrap().text(), "false");
    let glass = stage.glass();
    assert_eq!((glass.len(), glass[1].spec.title.as_str()), (2, "main"));
    // Closed by the user.
    stage.told();
    glass[1].tell(dux_scene::WindowEvent::CloseRequested);
    stage.turn();
    assert!(stage.told().contains(&"Window(Close { window: Key(1) })".to_owned()));
    assert_eq!(stage.glass().len(), 1);
}

#[test]
fn a_worker_opens_no_window_among_the_users_own_without_being_allowed_to() {
    let stage = shown();
    let mut events = named(1, "Enter your password");
    events.insert(1, WindowEvent::Floating { window: Key(1) });
    stage.windows(events);
    assert_eq!(stage.glass().len(), 1);
    assert!(stage.told().contains(&"Window(Close { window: Key(1) })".to_owned()));
}

#[test]
fn what_a_worker_prints_is_logged_as_the_workers() {
    #[derive(Clone, Default)]
    struct Output(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let stage = Stage::new(PLAIN);
    let output = Output::default();
    let config = LogConfig { color: false, output: Box::new(output.clone()), ..Default::default() };
    stage.root.engine().provide(Rc::new(Logger::new(&Env::default(), config)));
    stage.does([Event::Confined { landlock: 6 }, Event::Log("hello".into())]);
    let text = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    assert_eq!(text, "  INFO quickshell.sandbox.worker: shell.qml: hello\n");
}

#[test]
fn a_target_of_the_shell_is_called_before_one_of_a_worker() {
    let stage = Stage::new(
        r#"Scope {
            property string called: ""
            function keep() { sandbox.reservedIpcTargets = ["kept", "theirs"] }
            property Sandbox sandbox: Sandbox {
                entry: "/app/shell.qml"; running: true; ipcTargets: true; reservedIpcTargets: ["kept"]
            }
            property IpcHandler own: IpcHandler {
                target: "own"
                function go(): string { called += "shell"; return "here" }
            }
        }"#,
    );
    let target = |name: &str| RemoteTarget {
        name: name.into(),
        functions: vec![RemoteFunction { name: "go".into(), arguments: vec![("n".into(), "real".into())] }],
    };
    stage.does([Event::Targets { policy: 0, targets: ["own", "theirs", "kept"].map(target).into() }]);
    let mut registry = ipc::ipc_registry(stage.root.engine());
    let names = |r: &dyn IpcRegistry| r.targets().into_iter().map(|t| t.name).collect::<Vec<_>>();
    assert_eq!(names(&registry), ["own", "theirs"]);
    assert_eq!(registry.call("own", "go", Vec::new()), IpcValue::String("here".into()));
    stage.told();
    assert_eq!(registry.call("theirs", "go", vec![IpcValue::Real(0.1234567)]), IpcValue::Void);
    assert_eq!(stage.told(), [r#"CallTarget { target: "theirs", function: "go", arguments: ["0.1234567"] }"#]);

    // The name stays the shell's while its handler is off.
    let own = stage.root.get_named("own").unwrap().as_object().unwrap();
    set(&own, "enabled", false);
    assert!(registry.target("own").is_none());

    // A name that the shell keeps for itself is no worker's from then on, whatever list was on its way.
    let list = |policy| Event::Targets { policy, targets: ["theirs", "other"].map(target).into() };
    stage.does([list(0)]);
    stage.run("keep");
    assert_eq!(names(&registry), ["other"]);
    stage.does([Event::Targets { policy: 0, targets: vec![target("late")] }]);
    assert_eq!(names(&registry), ["other"]);
    stage.does([Event::Targets { policy: 1, targets: vec![target("new")] }]);
    assert_eq!(names(&registry), ["new"]);
    stage.set("running", false);
    assert!(names(&registry).is_empty());
}

#[test]
fn a_target_of_two_workers_is_the_firsts_for_as_long_as_it_has_it() {
    let stage = Stage::new(PLAIN);
    let called = Rc::new(RefCell::new(Vec::new()));
    let lists = |o: &Obj, who: &'static str, names: &[&str]| {
        let target = |name: &&str| WireTarget { name: name.to_string(), ..Default::default() };
        let called = called.clone();
        let ask = move |name: &str, _: &str, _| called.borrow_mut().push(format!("{who} {name}"));
        ipc::set_remote(o, names.iter().map(target).collect(), Rc::new(ask));
    };
    let (first, second) = (&stage.sandbox, &stage.root);
    let asks = |name: &str| {
        ipc::ipc_registry(stage.root.engine()).call(name, "go", Vec::new());
        called.take()
    };
    lists(first, "first", &["player"]);
    lists(second, "second", &["player", "other"]);
    lists(first, "first", &["player", "other"]);
    assert_eq!((asks("player"), asks("other")), (vec!["first player".into()], vec!["second other".into()]));
    ipc::remove_remote(first);
    assert_eq!(asks("player"), ["second player"]);
}

/// The shell of a worker, which does what a test says.
#[derive(Default)]
struct Told {
    notices: RefCell<Vec<Notice>>,
    asked: RefCell<Vec<Request>>,
    context: RefCell<serde_json::Map<String, Json>>,
}
impl Line for Rc<Told> {
    fn context(&self) -> serde_json::Map<String, Json> {
        self.context.borrow().clone()
    }
    fn on_notice(&self, wake: Wake) {
        wake()
    }
    fn take(&self) -> Vec<Notice> {
        self.notices.take()
    }
    fn send(&self, request: Request) {
        self.asked.borrow_mut().push(request)
    }
    fn relays_any(&self) -> bool {
        true
    }
    fn relays(&self, command: &[String]) -> bool {
        command[0] != "sh"
    }
}
struct Worker {
    root: Obj,
    shell: Rc<Told>,
    warnings: Rc<RefCell<Vec<String>>>,
}
impl Worker {
    fn new(body: &str) -> Self {
        let shell = Rc::new(Told::default());
        let warnings: Rc<RefCell<Vec<String>>> = Rc::default();
        let (line, said) = (shell.clone(), warnings.clone());
        let body = format!("import Quickshell.Io\nimport Quickshell.Sandbox\n{body}");
        let options = ShellConfig { env: Env::current(), ..Default::default() };
        let root = fake::prepared(&Fake::new(None, None), options, &body, move |e| {
            e.on_warning(move |w| said.borrow_mut().push(w.to_string()));
            e.provide(Rc::new(Link(Some(Rc::new(Shell::new(Box::new(line)))))));
        });
        reload(&root, None);
        let worker = Self { root, shell, warnings };
        worker.hears([]);
        worker
    }
    fn hears(&self, notices: impl IntoIterator<Item = Notice>) {
        self.shell.notices.borrow_mut().extend(notices);
        for _ in 0..4 {
            self.root.engine().poll()
        }
    }
    fn process(&self) -> (u64, ProcessRequest) {
        let asked = self.shell.asked.take();
        let found = asked.into_iter().find_map(|r| match r {
            Request::Process { call, request } => Some((call, request)),
            _ => None,
        });
        found.unwrap()
    }
    fn orders(&self) -> Vec<ProcessOrder> {
        let order = |r| if let Request::ToProcess { order, .. } = r { Some(order) } else { None };
        self.shell.asked.take().into_iter().filter_map(order).collect()
    }
    fn text(&self, name: &str) -> String {
        self.root.get_named(name).unwrap().text().to_string()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.root.destroy()
    }
}

#[test]
fn a_process_of_a_worker_is_the_shells_to_run() {
    let worker = Worker::new(
        r#"Scope {
            property string heard: ""
            property var process: Process {
                property list<string> callers: ["file:///plugin.qml"]
                command: ["notify", "hello"]; running: true; stdinEnabled: true
                workingDirectory: "/work"
                environment: ({ A: "1", B: null, C: undefined })
                stdout: SplitParser { onRead: line => heard += line + " " }
                onStarted: heard += "started " + processId + " "
                onExited: (code, status) => heard += "exited " + code + " " + status + " "
            }
        }"#,
    );
    let (call, request) = worker.process();
    assert_eq!((request.command, request.working_directory), (vec!["notify".into(), "hello".into()], "/work".into()));
    assert_eq!(request.environment, [("A".into(), Some("1".into())), ("B".into(), None)].into());
    assert!(request.streams.input && request.streams.output && !request.streams.errors && !request.detached);
    assert_eq!(request.callers, ["file:///plugin.qml", "file:///shell.qml"]);

    let report = |report| Notice::OfProcess { call, report };
    let output = |text: &str| report(ProcessReport::Output { stream: Stream::Output, bytes: text.into() });
    worker.hears([report(ProcessReport::Started { pid: 9 }), output("one\ntw"), output("o\nthree")]);
    let process = worker.root.get_named("process").unwrap().as_object().unwrap();
    _ = process.engine().invoke(&process, "write", &["typed".into()]);
    set(&process, "stdinEnabled", false);
    set(&process, "running", false);
    assert_eq!(
        worker.orders(),
        [ProcessOrder::Write(b"typed".to_vec()), ProcessOrder::EndInput, ProcessOrder::Signal(15)]
    );
    let end = Finished { exit_code: 4, crashed: false, timed_out: true };
    worker.hears([report(ProcessReport::Finished(Ok(end)))]);
    assert_eq!(worker.text("heard"), "started 9 one two three exited 4 1 ");
    assert_eq!(&*process.get_named("running").unwrap().text(), "false");

    // One that the shell won't run, and one that the plugin lets go.
    set(&process, "running", true);
    let (call, _) = worker.process();
    worker.hears([Notice::OfProcess { call, report: ProcessReport::Finished(Err("not allowed".into())) }]);
    assert_eq!(&*process.get_named("running").unwrap().text(), "false");
    assert!(worker.warnings.borrow()[0].contains("Process was not started: not allowed"));
    set(&process, "running", true);
    worker.process();
    process.destroy();
    assert_eq!(worker.orders(), [ProcessOrder::Forget]);
}

#[test]
fn a_process_gets_its_input_as_fast_as_it_takes_it() {
    let worker = Worker::new(
        r#"Scope {
            property var process: Process {
                command: ["slow"]; running: true; stdinEnabled: true
                onStarted: { write("x".repeat(1000000)); write("y"); stdinEnabled = false; write("late") }
            }
        }"#,
    );
    let (call, _) = worker.process();
    let hears = |report| {
        worker.hears([Notice::OfProcess { call, report }]);
        let size = |order| if let ProcessOrder::Write(bytes) = order { bytes.len() } else { 0 };
        worker.orders().into_iter().map(size).collect::<Vec<_>>()
    };
    let step = dux_sandbox::process::INPUT_STEP;
    assert_eq!(hears(ProcessReport::Started { pid: 9 }), [step]);
    assert!(hears(ProcessReport::Input(InputState::Held)).is_empty());
    assert_eq!(hears(ProcessReport::Input(InputState::Wanted)), [step]);
    assert_eq!(hears(ProcessReport::Input(InputState::Wanted)), [step]);
    // The last of it, and that there is no more.
    assert_eq!(hears(ProcessReport::Input(InputState::Wanted)), [1_000_001 - 3 * step, 0]);

    // One that reads no more gets no more, and nothing is kept for it.
    let worker = Worker::new(
        r#"Scope {
            property var process: Process {
                command: ["deaf"]; running: true; stdinEnabled: true
                onStarted: write("x".repeat(1000000))
            }
        }"#,
    );
    let (call, _) = worker.process();
    let report = |report| Notice::OfProcess { call, report };
    worker.hears([report(ProcessReport::Started { pid: 9 })]);
    worker.orders();
    worker.hears([InputState::Closed, InputState::Wanted].map(|state| report(ProcessReport::Input(state))));
    assert!(worker.orders().is_empty());
}

#[test]
fn a_process_that_the_shell_does_not_run_says_whose_it_is() {
    let worker = Worker::new(
        r#"Scope {
            property string heard: ""
            property var process: Process {
                command: ["sh", "-c", "echo $DUX_SANDBOX_CALLERS"]; running: true
                stdout: SplitParser { onRead: line => heard = line }
            }
        }"#,
    );
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while worker.text("heard").is_empty() && std::time::Instant::now() < end {
        worker.hears([]);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(worker.text("heard"), "file:///shell.qml");
}

#[test]
fn a_worker_calls_the_shell_and_hears_of_it() {
    let worker = Worker::new(
        r#"Scope {
            property string heard: ""
            property string color: SandboxHost.context.color ?? "none"
            Connections { target: SandboxHost; function onMessage(name, data) { heard += name + data } }
            Component.onCompleted: {
                SandboxHost.call("a", { n: 1, unset: undefined, run: () => 1, all: [undefined] }, (result, error) => heard += result + " " + error + " ")
                SandboxHost.call("b", null, (result, error) => heard += result + " " + error + " ")
            }
        }"#,
    );
    let calls: Vec<_> = worker.shell.asked.take();
    let [Request::Call { call: a, arguments, .. }, Request::Call { call: b, .. }, ..] = &calls[..] else {
        panic!("{calls:?}")
    };
    assert_eq!(arguments, &json!({ "n": 1, "all": [null] }));
    let context = json!({ "color": "red" }).as_object().unwrap().clone();
    worker.shell.context.replace(context.clone());
    worker.hears([
        Notice::Reply { call: *b, result: Err("no".into()) },
        Notice::Reply { call: *a, result: Ok(json!("yes")) },
        Notice::Reply { call: *a, result: Ok(json!("twice")) },
        Notice::Message { name: "m".into(), data: json!(5) },
        Notice::Context(context),
    ]);
    assert_eq!(worker.text("heard"), "undefined no yes undefined m5");
    assert_eq!(worker.text("color"), "red");
}

#[test]
fn a_message_finds_the_context_it_was_sent_with() {
    let worker = Worker::new(
        r#"Scope {
            property string heard: ""
            Connections { target: SandboxHost; function onMessage(name) { heard += name + SandboxHost.context.n } }
        }"#,
    );
    let context = |n: i32| json!({ "n": n }).as_object().unwrap().clone();
    let message = |name: &str| Notice::Message { name: name.into(), data: Json::Null };
    // The connection has the last one already.
    worker.shell.context.replace(context(2));
    worker.hears([Notice::Context(context(1)), message("a"), Notice::Context(context(2)), message("b")]);
    assert_eq!(worker.text("heard"), "a1b2");
}

#[test]
fn a_worker_lists_its_targets_and_is_called_by_them() {
    let worker = Worker::new(
        r#"Scope {
            property string heard: ""
            property var handler: IpcHandler {
                target: "player"
                function seek(to: int, who: string): void { heard += who + (to + 1) + " " }
            }
        }"#,
    );
    let lists = || {
        let list = |r| if let Request::Targets(targets) = r { Some(targets) } else { None };
        worker.shell.asked.take().into_iter().filter_map(list).collect::<Vec<_>>()
    };
    let [list] = &lists()[..] else { panic!() };
    assert_eq!((list[0].name.as_str(), list[0].functions[0].name.as_str()), ("player", "seek"));
    let call = |to: &str| Notice::CallTarget {
        target: "player".into(),
        function: "seek".into(),
        arguments: vec![to.into(), "me".into()],
    };
    worker.hears([call("later"), call("3")]);
    assert_eq!(worker.text("heard"), "me4 ");
    let handler = worker.root.get_named("handler").unwrap().as_object().unwrap();
    set(&handler, "enabled", false);
    worker.hears([]);
    assert_eq!(lists(), [Vec::new()]);

    // One that has none says so: the configuration before it may have had some.
    let reloaded = Worker::new("Scope {}");
    assert!(matches!(&reloaded.shell.asked.take()[..], [Request::Targets(none)] if none.is_empty()));
}
