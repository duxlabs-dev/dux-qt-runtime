//! The IPC of compositors against ones made up here. What the services should make of them was written down by the
//! C++ runtime, which can do so again:
//!
//! ```sh
//! DUX_QS=/path/to/dux-qt-runtime DUX_BLESS=1 cargo test -p dux-services --test compositor -- --ignored
//! ```
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use dux_services::compositor::hyprland::{
    Hyprland, HyprlandEvent, HyprlandMonitor, HyprlandStatus, HyprlandToplevel, HyprlandWorkspace,
};
use dux_services::compositor::i3::{I3, I3Event, I3Listener, I3Message, I3Monitor, I3Status, I3Workspace};
use dux_services::env::Env;
use dux_services::model::{Key, Model};
use dux_services::service::noop_waker;
use serde_json::{Value, json};

mod common;
use common::dbus::{CppShell, Shell, TestBus, Transcript, assert_golden};
use common::{TempDir, crowded, goes_on, logger, until};

/// What a relation shows as.
fn name_of<T>(model: &Model<T>, key: Option<Key>, name: impl Fn(&T) -> String) -> String {
    key.map_or("null".into(), |key| model.get(key).map_or("gone".into(), name))
}

#[derive(Default)]
struct SwayState {
    outputs: Value,
    workspaces: Value,
    requests: Vec<String>,
    clients: Vec<UnixStream>,
}

/// Answers with the outputs and workspaces it is given, and takes notes of everything else.
struct FakeSway {
    path: PathBuf,
    state: Arc<Mutex<SwayState>>,
}

fn sway_message(code: u32, payload: &str) -> Vec<u8> {
    [b"i3-ipc", &(payload.len() as u32).to_ne_bytes()[..], &code.to_ne_bytes(), payload.as_bytes()].concat()
}

impl FakeSway {
    fn start(path: PathBuf, outputs: Value, workspaces: Value) -> Self {
        let state = Arc::new(Mutex::new(SwayState { outputs, workspaces, ..Default::default() }));
        let listener = UnixListener::bind(&path).unwrap();
        let shared = state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut reader, state) = (stream.unwrap(), shared.clone());
                state.lock().unwrap().clients.push(reader.try_clone().unwrap());
                std::thread::spawn(move || {
                    let mut head = [0; 14];
                    while reader.read_exact(&mut head).is_ok() {
                        let number = |at: usize| u32::from_ne_bytes(head[at..at + 4].try_into().unwrap());
                        let mut payload = vec![0; number(6) as usize];
                        reader.read_exact(&mut payload).unwrap();
                        let (code, payload) = (number(10), String::from_utf8(payload).unwrap());
                        let mut state = state.lock().unwrap();
                        let reply = match code {
                            0 if payload.starts_with("bad") => json!([{"success": false, "error": "Unknown command"}]),
                            0 => json!([{"success": true}]),
                            1 => state.workspaces.clone(),
                            2 => json!({"success": true}),
                            3 => state.outputs.clone(),
                            _ => panic!("{code}"),
                        };
                        if !matches!(code, 1 | 3) {
                            state.requests.push(format!("{code} {payload}"));
                        }
                        reader.write_all(&sway_message(code, &reply.to_string())).unwrap();
                    }
                });
            }
        });
        Self { path, state }
    }

    fn send(&self, bytes: &[u8]) {
        for client in &mut self.state.lock().unwrap().clients {
            _ = client.write_all(bytes);
        }
    }

    fn event(&self, code: u32, payload: &Value) {
        self.send(&sway_message(code | 1 << 31, &payload.to_string()));
    }

    fn workspace(&self, change: &str, current: Value, old: Value) {
        self.event(0, &json!({"change": change, "current": current, "old": old}));
    }

    fn requests(&self) -> String {
        let requests = std::mem::take(&mut self.state.lock().unwrap().requests);
        requests.iter().map(|request| format!("> {request}\n")).collect()
    }
}

#[derive(Default)]
struct I3Copy {
    monitors: Model<I3Monitor>,
    workspaces: Model<I3Workspace>,
    status: I3Status,
    connected: u32,
    log: Vec<String>,
}

struct I3Shell {
    i3: I3,
    copy: I3Copy,
}

impl I3Shell {
    fn start(path: &Path) -> Self {
        let env = Env::default().with("SWAYSOCK", path.to_str().unwrap());
        Self { i3: I3::start(&env, &logger().0, noop_waker()), copy: I3Copy::default() }
    }

    fn update(&mut self) -> &I3Copy {
        for event in self.i3.drain() {
            match event {
                I3Event::Connected => self.copy.connected += 1,
                I3Event::Monitor(event) => self.copy.monitors.apply(event),
                I3Event::Workspace(event) => self.copy.workspaces.apply(event),
                I3Event::Changed(change) => self.copy.status.apply(change),
                I3Event::RawEvent(message) => {
                    let data: Value = serde_json::from_str(&message.data).unwrap();
                    let change = data["change"].as_str().unwrap_or_default();
                    self.copy.log.push(format!("{} {change}", message.kind));
                }
            }
        }
        &self.copy
    }
}

impl Shell for I3Shell {
    fn dump(&mut self) -> String {
        let I3Copy { monitors, workspaces, status, log, .. } = self.update();
        let monitor = |key| name_of(monitors, key, |monitor| monitor.name.clone());
        let workspace = |key| name_of(workspaces, key, |workspace| workspace.name.clone());
        let mut lines = vec![format!("{}|{}", monitor(status.focused_monitor), workspace(status.focused_workspace))];
        for (_, m) in monitors.iter() {
            let size = format!("{}|{}|{}|{}|{}", m.x, m.y, m.width, m.height, m.scale);
            let (active, fields) = (workspace(m.active_workspace), m.last_ipc_object.len());
            lines.push(format!("M {}|{}|{}|{active}|{size}|{}|{fields}", m.id, m.name, m.power, m.focused));
        }
        for (_, w) in workspaces.iter() {
            let state = format!("{}|{}|{}", w.urgent, w.active, w.focused);
            let (monitor, fields) = (monitor(w.monitor), w.last_ipc_object.len());
            lines.push(format!("W {}|{}|{}|{state}|{monitor}|{fields}", w.id, w.name, w.number));
        }
        lines.push(log[log.len().saturating_sub(3)..].join(","));
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        match command.split('"').collect::<Vec<_>>()[..] {
            ["I3.dispatch(", command, ")"] => self.i3.dispatch(command),
            ["I3.findWorkspaceByName(", name, ").activate()"] => {
                let copy = self.update();
                let key = copy.workspaces.find(|workspace| workspace.name == name).unwrap();
                let number = copy.workspaces.get(key).unwrap().number;
                self.i3.activate_workspace(number);
            }
            ["I3.refreshMonitors()"] => self.i3.refresh_monitors(),
            ["I3.refreshWorkspaces()"] => self.i3.refresh_workspaces(),
            _ => panic!("{command}"),
        }
    }
}

const I3_QML: &str = r#"
    property var log: []
    Connections {
        target: I3
        function onRawEvent(event) { root.log.push(event.type + " " + (JSON.parse(event.data).change ?? "")); }
    }
    function named(object) { return object === null ? "null" : object.name; }
    function dump() {
        const lines = [[named(I3.focusedMonitor), named(I3.focusedWorkspace)].join("|")];
        for (const m of I3.monitors.values)
            lines.push("M " + [m.id, m.name, m.power, named(m.activeWorkspace), m.x, m.y, m.width, m.height, m.scale,
                m.focused, Object.keys(m.lastIpcObject).length].join("|"));
        for (const w of I3.workspaces.values)
            lines.push("W " + [w.id, w.name, w.number, w.urgent, w.active, w.focused, named(w.monitor),
                Object.keys(w.lastIpcObject).length].join("|"));
        lines.push(log.slice(-3).join());
        return lines.join("\n");
    }
"#;

fn sway_output(id: i32, name: &str, x: i32, workspace: &str) -> Value {
    let rect = json!({"x": x, "y": 0, "width": 1920, "height": 1080});
    json!({"id": id, "name": name, "power": true, "scale": 1.5, "current_workspace": workspace, "rect": rect})
}

fn sway_workspace(id: i32, number: i32, output: &str) -> Value {
    json!({"id": id, "name": number.to_string(), "num": number, "output": output, "urgent": false, "focused": false})
}

fn with(mut value: Value, name: &str, field: impl Into<Value>) -> Value {
    value[name] = field.into();
    value
}

fn i3_scenario(start: &dyn Fn(&TestBus, &Path) -> Box<dyn Shell>) {
    let Some(bus) = TestBus::new() else { return };
    let space = sway_workspace;
    let outputs = json!([sway_output(3, "DP-1", 0, "1"), sway_output(4, "eDP-1", 1920, "2")]);
    let spaces = json!([space(12, 2, "eDP-1"), with(space(11, 1, "DP-1"), "focused", true), space(15, 5, "DP-1")]);
    let sway = FakeSway::start(bus.dir.path().join("sway.sock"), outputs.clone(), spaces);
    let mut shell = start(&bus, &sway.path);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    let run = |t: &mut Transcript, command: &str| {
        t.run(command, &[]);
        t.text += &sway.requests();
    };
    t.step("start", &[], || {});
    // The C++ runtime asks for I3 when it is first used, and gets the subscription of its listener as well.
    t.text += &sway.requests();
    run(&mut t, "I3.dispatch(\"exec foot\")");
    run(&mut t, "I3.dispatch(\"bad\")");
    run(&mut t, "I3.findWorkspaceByName(\"5\").activate()");

    t.step("focus", &[], || sway.workspace("focus", space(15, 5, "DP-1"), space(11, 1, "DP-1")));
    t.step("a new workspace", &[], || sway.workspace("init", space(13, 3, "eDP-1"), Value::Null));
    t.step("focus on another monitor", &[], || sway.workspace("focus", space(13, 3, "eDP-1"), space(15, 5, "DP-1")));
    t.step("urgent", &[], || {
        sway.workspace("urgent", with(space(11, 1, "DP-1"), "urgent", true), Value::Null);
    });
    t.step("moved", &[], || sway.workspace("move", space(11, 1, "eDP-1"), Value::Null));
    t.step("empty", &[], || sway.workspace("empty", space(12, 2, "eDP-1"), Value::Null));
    t.step("empty and shown", &[], || sway.workspace("empty", space(13, 3, "eDP-1"), Value::Null));
    t.step("empty but unknown", &[], || sway.workspace("empty", space(99, 99, "eDP-1"), Value::Null));
    t.step("a workspace on a monitor that comes later", &[], || {
        sway.workspace("init", space(17, 7, "HDMI-1"), Value::Null);
    });
    t.step("which has come", &[], || {
        let new = [sway_output(3, "DP-1", 0, "5"), outputs[1].clone(), sway_output(5, "HDMI-1", 3840, "7")];
        sway.state.lock().unwrap().outputs = json!(new);
        sway.event(1, &json!({"change": "unspecified"}));
    });
    t.step("focus back", &[], || sway.workspace("focus", space(15, 5, "DP-1"), space(17, 7, "HDMI-1")));
    // Not the focused one, after which the C++ runtime crashes.
    t.step("monitors that went", &[], || {
        sway.state.lock().unwrap().outputs = json!([sway_output(3, "DP-1", 0, "5")]);
        sway.event(1, &json!({"change": "unspecified"}));
    });
    t.step("a new config", &[], || {
        let spaces = json!([space(15, 5, "DP-1"), with(space(18, 8, "DP-1"), "focused", true)]);
        sway.state.lock().unwrap().workspaces = spaces;
        sway.workspace("reload", Value::Null, Value::Null);
    });
    run(&mut t, "I3.refreshMonitors()");
    run(&mut t, "I3.refreshWorkspaces()");
    t.step("an event of another type", &[], || sway.event(3, &json!({"change": "new"})));
    assert_golden("i3", &t.text);
}

#[test]
fn i3() {
    i3_scenario(&|_, path| Box::new(I3Shell::start(path)));
}

#[test]
#[ignore = "needs the C++ runtime"]
fn i3_cpp() {
    i3_scenario(&|bus, path| {
        Box::new(CppShell::start_with(bus, "import Quickshell.I3", I3_QML, &[("SWAYSOCK", path.to_str().unwrap())]))
    });
}

/// The C++ runtime loses these: it looks for a workspace by its new name, doesn't list one that it first hears of when
/// it is focused, doesn't sort them again, and goes on using a focused monitor that is gone.
#[test]
fn i3_workspaces_may_be_renamed_and_appear_with_focus() {
    let dir = TempDir::new();
    let space = sway_workspace;
    let sway = FakeSway::start(
        dir.path().join("sway.sock"),
        json!([sway_output(3, "DP-1", 0, "1")]),
        json!([with(space(11, 1, "DP-1"), "focused", true), space(12, 2, "DP-1")]),
    );
    let mut shell = I3Shell::start(&sway.path);
    let mut wait = |names: &str, focused: &str| {
        until(names, || {
            let copy = shell.update();
            let list: Vec<_> = copy.workspaces.iter().map(|(_, workspace)| workspace.name.clone()).collect();
            let name = name_of(&copy.workspaces, copy.status.focused_workspace, |workspace| workspace.name.clone());
            list.join(",") == names && name == focused
        });
    };
    wait("1,2", "1");
    // After which the C++ runtime is late by one.
    sway.send(&sway_message(0x8000_0099, "{}"));
    sway.send(&sway_message(0x8000_0007, "not json"));
    sway.workspace("rename", with(space(11, 3, "DP-1"), "name", "3: mail"), Value::Null);
    wait("2,3: mail", "3: mail");
    sway.workspace("focus", space(14, 1, "DP-1"), Value::Null);
    wait("1,2,3: mail", "1");
    sway.state.lock().unwrap().outputs = json!([]);
    sway.event(1, &json!({"change": "unspecified"}));
    wait("1,2,3: mail", "null");
}

/// As i3 does when it restarts in place, and with something that isn't the protocol. The focus moves while there is no
/// connection, and no event tells of it. Quickshell doesn't connect again.
#[test]
fn i3_is_connected_to_again() {
    let dir = TempDir::new();
    let path = dir.path().join("sway.sock");
    let outputs = json!([sway_output(3, "DP-1", 0, "1"), sway_output(4, "eDP-1", 1920, "2")]);
    let spaces = |focused| {
        let space = |number, output| with(sway_workspace(number, number, output), "focused", number == focused);
        json!([space(1, "DP-1"), space(2, "eDP-1")])
    };
    let sway = FakeSway::start(path.clone(), outputs.clone(), spaces(1));
    let mut shell = I3Shell::start(&path);
    let mut wait = |monitor: &str, workspace: &str, connections| {
        until(monitor, || {
            let copy = shell.update();
            copy.workspaces.len() == 2
                && copy.connected == connections
                && name_of(&copy.monitors, copy.status.focused_monitor, |monitor| monitor.name.clone()) == monitor
                && name_of(&copy.workspaces, copy.status.focused_workspace, |space| space.name.clone()) == workspace
        });
    };
    wait("DP-1", "1", 1);
    std::fs::remove_file(&path).unwrap();
    let again = FakeSway::start(path.clone(), outputs, spaces(2));
    for client in &sway.state.lock().unwrap().clients {
        client.shutdown(std::net::Shutdown::Both).unwrap();
    }
    wait("eDP-1", "2", 2);
    again.state.lock().unwrap().workspaces = spaces(0);
    again.send(b"HTTP/1.1 400 Bad Request\r\n\r\n");
    wait("null", "null", 3);
}

#[test]
fn i3_that_hangs_holds_up_nothing_else_and_is_connected_to_later() {
    let dir = TempDir::new();
    let path = dir.path().join("sway.sock");
    let (listener, _waiting) = crowded(&path);
    let env = Env::default().with("SWAYSOCK", path.to_str().unwrap());
    let _i3 = I3::start(&env, &logger().0, noop_waker());
    assert!(goes_on(&env));
    listener.accept().unwrap();
    listener.set_nonblocking(true).unwrap();
    until("connected", || listener.accept().is_ok());
}

#[test]
fn i3_listeners_get_what_they_subscribe_to() {
    let dir = TempDir::new();
    let sway = FakeSway::start(dir.path().join("sway.sock"), json!([]), json!([]));
    let env = Env::default().with("I3SOCK", sway.path.to_str().unwrap());
    let nothing = I3Listener::start(&env, &logger().0, Vec::new(), noop_waker());
    let listener = I3Listener::start(&env, &logger().0, vec!["input".into(), "tick".into()], noop_waker());
    let mut seen = Vec::new();
    until("it subscribes", || {
        seen.extend(listener.drain());
        !seen.is_empty()
    });
    assert_eq!(sway.requests(), "> 2 [\"input\",\"tick\"]\n");
    sway.event(7, &json!({"first": true}));
    until("a tick", || {
        seen.extend(listener.drain());
        seen.len() == 2
    });
    assert_eq!(seen[1], I3Message { kind: "tick", data: "{\"first\":true}".into() });
    assert_eq!(nothing.drain().count(), 0);
}

#[derive(Default)]
struct HyprlandState {
    answers: BTreeMap<&'static str, String>,
    requests: Vec<String>,
    clients: Vec<UnixStream>,
}

/// Answers with what it is given, and takes notes of dispatchers.
struct FakeHyprland {
    state: Arc<Mutex<HyprlandState>>,
}

const SIGNATURE: &str = "test_1";

impl FakeHyprland {
    fn start(runtime: &Path) -> Self {
        let directory = runtime.join("hypr").join(SIGNATURE);
        std::fs::create_dir_all(&directory).unwrap();
        let this = Self { state: Arc::default() };
        let requests = UnixListener::bind(directory.join(".socket.sock")).unwrap();
        let state = this.state.clone();
        std::thread::spawn(move || {
            for stream in requests.incoming() {
                let mut stream = stream.unwrap();
                let mut request = vec![0; 1024];
                let length = stream.read(&mut request).unwrap();
                let request = std::str::from_utf8(&request[..length]).unwrap();
                let mut state = state.lock().unwrap();
                let answer = state.answers.get(request).cloned().unwrap_or_else(|| {
                    state.requests.push(request.to_owned());
                    if request.contains("bad") { "Invalid dispatcher" } else { "ok" }.into()
                });
                _ = stream.write_all(answer.as_bytes());
            }
        });
        this.listen(&directory.join(".socket2.sock"));
        this
    }

    fn listen(&self, path: &Path) {
        let listener = UnixListener::bind(path).unwrap();
        let state = self.state.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                state.lock().unwrap().clients.push(stream.unwrap());
            }
        });
    }

    fn answer(&self, request: &'static str, answer: &Value) {
        self.state.lock().unwrap().answers.insert(request, answer.to_string());
    }

    fn send(&self, events: &str) {
        for client in &mut self.state.lock().unwrap().clients {
            client.write_all(events.as_bytes()).unwrap();
        }
    }

    fn requests(&self) -> String {
        let requests = std::mem::take(&mut self.state.lock().unwrap().requests);
        requests.iter().map(|request| format!("> {request}\n")).collect()
    }
}

#[derive(Default)]
struct HyprlandCopy {
    monitors: Model<HyprlandMonitor>,
    workspaces: Model<HyprlandWorkspace>,
    toplevels: Model<HyprlandToplevel>,
    status: HyprlandStatus,
    connected: u32,
    log: Vec<String>,
}

struct HyprlandShell {
    hyprland: Hyprland,
    copy: HyprlandCopy,
}

impl HyprlandShell {
    fn start(runtime: &Path) -> Self {
        let env = Env::default()
            .with("XDG_RUNTIME_DIR", runtime.to_str().unwrap())
            .with("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE);
        Self { hyprland: Hyprland::start(&env, &logger().0, noop_waker()), copy: HyprlandCopy::default() }
    }

    fn update(&mut self) -> &HyprlandCopy {
        for event in self.hyprland.drain() {
            match event {
                HyprlandEvent::Connected => self.copy.connected += 1,
                HyprlandEvent::Monitor(event) => self.copy.monitors.apply(event),
                HyprlandEvent::Workspace(event) => self.copy.workspaces.apply(event),
                HyprlandEvent::Toplevel(event) => self.copy.toplevels.apply(event),
                HyprlandEvent::Changed(change) => self.copy.status.apply(change),
                HyprlandEvent::RawEvent(message) => {
                    self.copy.log.push(format!("{} {}", message.name, message.parse(2).join(";")));
                }
            }
        }
        &self.copy
    }
}

impl Shell for HyprlandShell {
    fn dump(&mut self) -> String {
        let HyprlandCopy { monitors, workspaces, toplevels, status, log, .. } = self.update();
        let monitor = |key| name_of(monitors, key, |monitor| monitor.name.clone());
        let workspace = |key| name_of(workspaces, key, |workspace| workspace.name.clone());
        let toplevel = |key| name_of(toplevels, key, |toplevel| format!("{:x}", toplevel.address));
        let mut lines = vec![format!(
            "{}|{}|{}|{}",
            status.using_lua,
            monitor(status.focused_monitor),
            workspace(status.focused_workspace),
            toplevel(status.active_toplevel)
        )];
        for (_, m) in monitors.iter() {
            let size = format!("{}|{}|{}|{}|{}", m.x, m.y, m.width, m.height, m.scale);
            let shown = format!("{}|{}", workspace(m.active_workspace), workspace(m.special_workspace));
            let fields = m.last_ipc_object.len();
            lines.push(format!("M {}|{}|{}|{size}|{shown}|{fields}", m.id, m.name, m.description));
        }
        for (_, w) in workspaces.iter() {
            let state = format!("{}|{}|{}|{}", w.active, w.focused, w.urgent, w.has_fullscreen);
            let list: Vec<_> = w.toplevels.iter().map(|key| toplevel(Some(*key))).collect();
            let (monitor, list, fields) = (monitor(w.monitor), list.join(","), w.last_ipc_object.len());
            lines.push(format!("W {}|{}|{}|{}|{state}|{monitor}|{list}|{fields}", w.address, w.id, w.kind, w.name));
        }
        for (key, t) in toplevels.iter() {
            let (address, place) = (toplevel(Some(key)), format!("{}|{}", workspace(t.workspace), monitor(t.monitor)));
            let fields = t.last_ipc_object.len();
            lines.push(format!("T {address}|{}|{}|{}|{place}|{fields}", t.title, t.activated, t.urgent));
        }
        lines.push(log[log.len().saturating_sub(3)..].join(","));
        lines.join("\n")
    }

    fn run(&mut self, command: &str) {
        match command.split('"').collect::<Vec<_>>()[..] {
            ["Hyprland.dispatch(", request, ")"] => self.hyprland.dispatch(request),
            ["activate(", name, ")"] => self.hyprland.activate_workspace(name),
            ["Hyprland.refreshMonitors()"] => self.hyprland.refresh_monitors(),
            ["Hyprland.refreshWorkspaces()"] => self.hyprland.refresh_workspaces(),
            ["Hyprland.refreshToplevels()"] => self.hyprland.refresh_toplevels(),
            _ => panic!("{command}"),
        }
    }
}

const HYPRLAND_QML: &str = r#"
    property var log: []
    Connections {
        target: Hyprland
        function onRawEvent(event) { root.log.push(event.name + " " + event.parse(2).join(";")); }
    }
    function named(object) { return object === null ? "null" : object.name; }
    function activate(name) { Hyprland.workspaces.values.find(w => w.name === name).activate(); }
    function dump() {
        const active = Hyprland.activeToplevel;
        const lines = [[Hyprland.usingLua, named(Hyprland.focusedMonitor), named(Hyprland.focusedWorkspace),
            active === null ? "null" : active.address].join("|")];
        for (const m of Hyprland.monitors.values)
            lines.push("M " + [m.id, m.name, m.description, m.x, m.y, m.width, m.height, m.scale,
                named(m.activeWorkspace), named(m.specialWorkspace),
                Object.keys(m.lastIpcObject).length].join("|"));
        for (const w of Hyprland.workspaces.values)
            lines.push("W " + [w.address, w.id, HyprlandWorkspaceType.toString(w.type), w.name, w.active, w.focused,
                w.urgent, w.hasFullscreen, named(w.monitor), w.toplevels.values.map(t => t.address).join(),
                Object.keys(w.lastIpcObject).length].join("|"));
        for (const t of Hyprland.toplevels.values)
            lines.push("T " + [t.address, t.title, t.activated, t.urgent, named(t.workspace), named(t.monitor),
                Object.keys(t.lastIpcObject).length].join("|"));
        lines.push(log.slice(-3).join());
        return lines.join("\n");
    }
"#;

/// Makes what Hyprland would answer. Since 0.57, workspaces have an address and a type.
#[derive(Clone, Copy)]
struct HyprlandVersion {
    addresses: bool,
}

impl HyprlandVersion {
    /// What events call a workspace that older versions only name.
    fn named(self, address: i32, name: &str) -> String {
        if self.addresses { address.to_string() } else { name.to_owned() }
    }

    fn short(self, id: i32, name: &str) -> Value {
        let value = json!({"id": id, "name": name});
        if self.addresses { with(value, "address", id.to_string()) } else { value }
    }

    fn workspace(self, id: i32, name: &str, monitor: (i32, &str), fullscreen: bool) -> Value {
        let mut value = self.short(id, name);
        if self.addresses {
            value["type"] = if name.starts_with("special") { "special" } else { "normal" }.into();
        }
        with(with(with(value, "monitorID", monitor.0), "monitor", monitor.1), "hasfullscreen", fullscreen)
    }

    fn monitor(self, id: i32, name: &str, active: (i32, &str), special: (i32, &str), focused: bool) -> Value {
        json!({
            "id": id, "name": name, "description": format!("Screen {name}, big"), "x": id * 1920, "y": 0,
            "width": 1920, "height": 1080, "scale": 1.25, "focused": focused,
            "activeWorkspace": self.short(active.0, active.1), "specialWorkspace": self.short(special.0, special.1),
        })
    }

    fn client(self, address: &str, workspace: (i32, &str), title: &str) -> Value {
        json!({"address": address, "title": title, "workspace": self.short(workspace.0, workspace.1), "class": "foot"})
    }
}

type StartHyprland<'a> = &'a dyn Fn(&TestBus, &Path) -> Box<dyn Shell>;

fn hyprland_scenario(golden: &str, version: HyprlandVersion, start: StartHyprland) {
    let Some(bus) = TestBus::new() else { return };
    let runtime = PathBuf::from(bus.env.get("XDG_RUNTIME_DIR").unwrap());
    let hyprland = FakeHyprland::start(&runtime);
    let (none, first, second) = ((0, ""), (0, "DP-1"), (1, "HDMI-1"));
    let provider = if version.addresses { json!({"configProvider": "lua"}) } else { json!({}) };
    hyprland.answer("j/status", &provider);
    hyprland.answer(
        "j/monitors",
        &json!([
            version.monitor(0, "DP-1", (1, "1"), none, true),
            version.monitor(1, "HDMI-1", (2, "2"), (-98, "special:notes"), false),
        ]),
    );
    let spaces = [
        version.workspace(2, "2", second, false),
        version.workspace(1, "1", first, false),
        version.workspace(-98, "special:notes", second, false),
        version.workspace(-1337, "web", first, true),
    ];
    hyprland.answer("j/workspaces", &json!(spaces));
    let clients = [version.client("0xa1", (1, "1"), "One"), version.client("0xb2", (2, "2"), "Two, too")];
    hyprland.answer("j/clients", &json!(clients));
    hyprland.answer("j/activewindow", &json!({}));

    let mut shell = start(&bus, &runtime);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    let run = |t: &mut Transcript, command: &str| {
        t.run(command, &[]);
        t.text += &hyprland.requests();
    };
    t.step("start", &[], || {});
    run(&mut t, "Hyprland.dispatch(\"exec foot\")");
    run(&mut t, "Hyprland.dispatch(\"bad\")");
    run(&mut t, "activate(\"web\")");
    let one = version.named(1, "1");
    let send = |t: &mut Transcript, events: &str| t.step(events.trim_end(), &[], || hyprland.send(events));

    send(&mut t, "activewindow>>foot,One\nactivewindowv2>>a1\n");
    send(&mut t, &format!("openwindow>>c3,{one},foot,Three, the third\n"));
    send(&mut t, "windowtitlev2>>c3,Now, then\nwindowtitlev2>>ffff,Unknown\n");
    send(&mut t, "workspacev2>>-1337,web\n");
    send(&mut t, "urgent>>c3\n");
    send(&mut t, "urgent>>b2\n");
    send(&mut t, "activewindowv2>>c3\n");
    send(&mut t, &format!("movewindowv2>>a1,-1337,{}\n", version.named(-1337, "web")));
    send(&mut t, "urgent>>a1\n");
    send(&mut t, &format!("focusedmon>>HDMI-1,{}\n", version.named(2, "2")));
    send(&mut t, "activespecialv2>>-98,special:notes,DP-1\nactivespecialv2>>,,HDMI-1\n");
    send(&mut t, "moveworkspacev2>>1,1,HDMI-1\n");
    send(&mut t, "createworkspacev2>>5,5\n");
    send(&mut t, "changeworkspaceid>>5,3\n");
    send(&mut t, "renameworkspace>>3,mail\n");
    let mut spaces = spaces.to_vec();
    spaces.push(version.workspace(3, "mail", second, false));
    spaces[0] = version.workspace(2, "2", second, true);
    hyprland.answer("j/workspaces", &json!(spaces));
    send(&mut t, "fullscreen>>1\n");
    send(&mut t, "closewindow>>c3\nclosewindow>>c3\n");
    send(&mut t, "destroyworkspacev2>>3,mail\n");
    send(&mut t, "focusedmon>>eDP-1,?\n");
    hyprland.answer(
        "j/monitors",
        &json!([version.monitor(0, "DP-1", (1, "1"), none, false), version.monitor(2, "eDP-1", (6, "6"), none, true),]),
    );
    send(&mut t, "monitoraddedv2>>2,eDP-1,Built in\n");
    send(&mut t, "monitorremoved>>HDMI-1\n");
    hyprland.answer(
        "j/workspaces",
        &json!([version.workspace(1, "1", first, false), version.workspace(6, "6", (2, "eDP-1"), false),]),
    );
    hyprland.answer("j/clients", &json!([version.client("0xd4", (6, "6"), "Four"), version.client("", none, "")]));
    send(&mut t, "configreloaded>>\n");
    hyprland.answer("j/clients", &json!([version.client("0xd4", (1, "1"), "Moved")]));
    run(&mut t, "Hyprland.refreshToplevels()");
    hyprland.answer("j/monitors", &json!("no list"));
    run(&mut t, "Hyprland.refreshMonitors()");
    run(&mut t, "Hyprland.refreshWorkspaces()");
    send(&mut t, "something>>else,and,more\n");
    assert_golden(golden, &t.text);
}

#[test]
fn hyprland() {
    let version = HyprlandVersion { addresses: false };
    hyprland_scenario("hyprland", version, &|_, runtime| Box::new(HyprlandShell::start(runtime)));
}

#[test]
fn hyprland_057() {
    let version = HyprlandVersion { addresses: true };
    hyprland_scenario("hyprland_057", version, &|_, runtime| Box::new(HyprlandShell::start(runtime)));
}

#[test]
fn hyprland_tells_of_an_active_window_it_cannot_read() {
    let dir = TempDir::new();
    let _hyprland = FakeHyprland::start(dir.path());
    let env = Env::default()
        .with("XDG_RUNTIME_DIR", dir.path().to_str().unwrap())
        .with("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE);
    let (logger, output) = logger();
    let _service = Hyprland::start(&env, &logger, noop_waker());
    let mut said = String::new();
    until("the warning", || {
        said += &output.take();
        said.contains("Ignoring unparseable j/activewindow response")
    });
}

/// Needs a build that has its part for Hyprland.
fn hyprland_cpp_shell(bus: &TestBus) -> Box<dyn Shell> {
    let env = [("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE)];
    Box::new(CppShell::start_with(bus, "import Quickshell.Hyprland", HYPRLAND_QML, &env))
}

#[test]
#[ignore = "needs the C++ runtime"]
fn hyprland_cpp() {
    hyprland_scenario("hyprland", HyprlandVersion { addresses: false }, &|bus, _| hyprland_cpp_shell(bus));
}

#[test]
#[ignore = "needs the C++ runtime"]
fn hyprland_057_cpp() {
    hyprland_scenario("hyprland_057", HyprlandVersion { addresses: true }, &|bus, _| hyprland_cpp_shell(bus));
}

/// What happened in between is asked for. The window that has the focus is known from the start, and which monitor has
/// it, which the C++ runtime only finds out of those that it first hears of in an event.
#[test]
fn hyprland_is_connected_to_again() {
    let dir = TempDir::new();
    let version = HyprlandVersion { addresses: false };
    let hyprland = FakeHyprland::start(dir.path());
    let desktop = |id: i32| {
        let name = id.to_string();
        let space = (id, &*name);
        hyprland.answer("j/monitors", &json!([version.monitor(0, "DP-1", space, (0, ""), true)]));
        hyprland.answer("j/workspaces", &json!([version.workspace(id, &name, (0, "DP-1"), false)]));
        hyprland.answer("j/clients", &json!([version.client(&format!("0x{id}"), space, "Window")]));
        hyprland.answer("j/activewindow", &version.client(&format!("0x{id}"), space, "Window"));
    };
    desktop(1);
    let mut shell = HyprlandShell::start(dir.path());
    let mut wait = |name: &str, connected| {
        until(name, || {
            let copy = shell.update();
            let focused = name_of(&copy.workspaces, copy.status.focused_workspace, |workspace| workspace.name.clone());
            let active = name_of(&copy.toplevels, copy.status.active_toplevel, |t| format!("{:x}", t.address));
            let monitor_focused = copy.monitors.iter().any(|(_, monitor)| monitor.focused);
            copy.connected == connected
                && monitor_focused
                && focused == name
                && active == name
                && copy.workspaces.len() == 1
        });
    };
    wait("1", 1);
    for id in 2..=4 {
        desktop(id);
        // The service can be connected before this has accepted it.
        let mut clients = vec![];
        until("the connection", || {
            clients.append(&mut hyprland.state.lock().unwrap().clients);
            !clients.is_empty()
        });
        assert_eq!(clients.len(), 1);
        clients[0].shutdown(std::net::Shutdown::Both).unwrap();
        wait(&id.to_string(), id as u32);
    }
}

/// One whose requests the test answers itself, in its own time.
struct SlowHyprland {
    env: Env,
    requests: UnixListener,
    events: UnixListener,
    _dir: TempDir,
}

/// Like Hyprland since 0.57, this has nothing to do with somebody who has hung up, whatever they sent before.
#[track_caller]
fn read_request(listener: &UnixListener, expected: &str) -> UnixStream {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let mut stream = None;
    until(expected, || {
        stream = listener.accept().ok();
        stream.is_some()
    });
    let (mut stream, _) = stream.unwrap();
    let mut polled = [PollFd::new(&stream, PollFlags::IN)];
    poll(&mut polled, Some(&Timespec { tv_sec: 10, tv_nsec: 0 })).unwrap();
    assert_eq!(polled[0].revents(), PollFlags::IN, "{expected}");
    let mut request = vec![0; 1024];
    let length = stream.read(&mut request).unwrap();
    assert_eq!(std::str::from_utf8(&request[..length]).unwrap(), expected);
    stream
}

/// The queries of a first load, after the status.
const LOAD: [&str; 4] = ["j/monitors", "j/workspaces", "j/clients", "j/activewindow"];

impl SlowHyprland {
    fn new() -> Self {
        let dir = TempDir::new();
        let sockets = dir.path().join("hypr").join(SIGNATURE);
        std::fs::create_dir_all(&sockets).unwrap();
        let env = Env::default()
            .with("XDG_RUNTIME_DIR", dir.path().to_str().unwrap())
            .with("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE);
        let listen = |name| {
            let listener = UnixListener::bind(sockets.join(name)).unwrap();
            listener.set_nonblocking(true).unwrap();
            listener
        };
        Self { env, requests: listen(".socket.sock"), events: listen(".socket2.sock"), _dir: dir }
    }

    fn start(&self) -> HyprlandShell {
        let hyprland = Hyprland::start(&self.env, &logger().0, noop_waker());
        HyprlandShell { hyprland, copy: HyprlandCopy::default() }
    }

    /// The next request, which must be this one. It is answered on the stream, and once that is dropped.
    #[track_caller]
    fn asked(&self, expected: &str) -> UnixStream {
        read_request(&self.requests, expected)
    }

    #[track_caller]
    fn answer(&self, request: &str, answer: &Value) {
        self.asked(request).write_all(answer.to_string().as_bytes()).unwrap();
    }

    /// The connection that events go to.
    #[track_caller]
    fn connected(&self) -> UnixStream {
        let mut stream = None;
        until("events are listened to", || {
            stream = self.events.accept().ok();
            stream.is_some()
        });
        stream.unwrap().0
    }

    fn load(&self, desktop: &[Value; 4]) -> UnixStream {
        self.answer("j/status", &json!({}));
        let events = self.connected();
        LOAD.iter().zip(desktop).for_each(|(request, answer)| self.answer(request, answer));
        events
    }
}

/// Two windows on two workspaces, as answers to [`LOAD`].
fn small_desktop() -> [Value; 4] {
    let version = HyprlandVersion { addresses: false };
    let one = version.client("0xa1", (1, "1"), "One");
    let space = |id: i32| version.workspace(id, &id.to_string(), (0, "DP-1"), false);
    [
        json!([version.monitor(0, "DP-1", (1, "1"), (0, ""), true)]),
        json!([space(1), space(2)]),
        json!([one, version.client("0xb2", (2, "2"), "Two")]),
        one,
    ]
}

/// The workspace that has the focus, and the windows.
fn windows(copy: &HyprlandCopy) -> String {
    let workspace = |key| name_of(&copy.workspaces, key, |workspace| workspace.name.clone());
    let mut windows: Vec<_> = copy.toplevels.iter().map(|(_, window)| window).collect();
    windows.sort_by_key(|window| window.address);
    let window = |w: &HyprlandToplevel| {
        let active = if w.activated { "*" } else { "" };
        format!(" {:x}{active}:{}:{}", w.address, workspace(w.workspace), w.title)
    };
    workspace(copy.status.focused_workspace) + &windows.into_iter().map(window).collect::<String>()
}

#[test]
fn hyprland_that_is_slow_holds_up_nothing_else() {
    let hyprland = SlowHyprland::new();
    let mut shell = hyprland.start();
    let status = hyprland.asked("j/status");
    assert!(goes_on(&hyprland.env), "the status");
    drop(status);
    for (request, answer) in LOAD.iter().zip(small_desktop()) {
        let mut stream = hyprland.asked(request);
        assert!(goes_on(&hyprland.env), "{request}");
        // Nobody sees half of a desktop.
        assert_eq!(windows(shell.update()), "null", "{request}");
        stream.write_all(answer.to_string().as_bytes()).unwrap();
    }
    until("it is loaded", || windows(shell.update()) == "1 a1*:1:One b2:2:Two");
    shell.hyprland.dispatch("workspace 2");
    let _dispatch = hyprland.asked("dispatch workspace 2");
    assert!(goes_on(&hyprland.env), "a dispatcher");
}

/// Whatever is being asked when a window closes, opens, moves, gets the focus or another title.
#[test]
fn hyprland_answers_never_undo_later_events() {
    let events = "closewindow>>a1\nopenwindow>>c3,2,foot,Three\nmovewindowv2>>b2,1,1\nwindowtitlev2>>b2,Renamed\n\
        activewindowv2>>b2\ncreateworkspacev2>>3,3\nworkspacev2>>3,3\n";
    for during in LOAD {
        let hyprland = SlowHyprland::new();
        let mut shell = hyprland.start();
        hyprland.answer("j/status", &json!({}));
        let mut socket = hyprland.connected();
        for (request, answer) in LOAD.iter().zip(small_desktop()) {
            let mut stream = hyprland.asked(request);
            if *request == during {
                socket.write_all(events.as_bytes()).unwrap();
                // Time to read them before the answer, which is older.
                assert!(goes_on(&hyprland.env));
            }
            stream.write_all(answer.to_string().as_bytes()).unwrap();
        }
        until(during, || windows(shell.update()) == "3 b2*:1:Renamed c3:2:Three");
    }
}

/// What is asked for in the meantime is asked once, but never before a dispatcher that was there first, which may
/// change it.
#[test]
fn hyprland_is_asked_in_order() {
    let hyprland = SlowHyprland::new();
    let desktop = small_desktop();
    let mut shell = hyprland.start();
    let _events = hyprland.load(&desktop);
    until("it is loaded", || windows(shell.update()) == "1 a1*:1:One b2:2:Two");

    shell.hyprland.dispatch("first");
    let first = hyprland.asked("dispatch first");
    // Each of them has its place in the queue before the next.
    shell.hyprland.refresh_workspaces();
    assert!(goes_on(&hyprland.env));
    shell.hyprland.dispatch("second");
    for _ in 0..2 {
        shell.hyprland.refresh_toplevels();
        assert!(goes_on(&hyprland.env));
    }
    shell.hyprland.dispatch("third");
    drop(first);
    hyprland.answer("j/workspaces", &desktop[1]);
    drop(hyprland.asked("dispatch second"));
    hyprland.answer("j/clients", &json!([desktop[3]]));
    drop(hyprland.asked("dispatch third"));
    until("the windows that are left", || windows(shell.update()) == "1 a1*:1:One");
}

/// One that is cut off in the middle says nothing, but the others still count, and so does an event that waited.
#[test]
fn hyprland_answers_may_be_broken_or_huge() {
    let version = HyprlandVersion { addresses: false };
    let hyprland = SlowHyprland::new();
    let desktop = small_desktop();
    let mut shell = hyprland.start();
    let mut events = hyprland.load(&desktop);
    until("it is loaded", || windows(shell.update()) == "1 a1*:1:One b2:2:Two");
    events.write_all(b"configreloaded>>\n").unwrap();
    hyprland.answer("j/monitors", &desktop[0]);
    let mut workspaces = hyprland.asked("j/workspaces");
    events.write_all(b"windowtitlev2>>b2,Renamed\n").unwrap();
    assert!(goes_on(&hyprland.env));
    workspaces.write_all(b"[{").unwrap();
    drop(workspaces);
    let mut now = desktop[2].clone();
    now[0]["title"] = "Another".into();
    hyprland.answer("j/clients", &now);
    until("what could be read, and the event", || windows(shell.update()) == "1 a1*:1:Another b2:2:Renamed");

    let title = "a long title ".repeat(400);
    let many = (1000..1500).map(|id| version.client(&format!("{id:x}"), (1, "1"), &format!("{title}{id}")));
    let many = Value::from_iter(many).to_string();
    // More than is read at once.
    assert!(many.len() > 2 << 20);
    shell.hyprland.refresh_toplevels();
    let mut stream = hyprland.asked("j/clients");
    many.as_bytes().chunks(9999).for_each(|piece| stream.write_all(piece).unwrap());
    drop(stream);
    until("all windows", || {
        let windows = &shell.update().toplevels;
        windows.len() == 500 && windows.iter().all(|(_, w)| w.title == format!("{title}{}", w.address))
    });
}

/// As when the config is loaded again, even if Hyprland is behind and has yet to say how it is told. It must not be hung
/// up on before it has read that.
#[test]
fn hyprland_is_still_told_what_to_do_when_the_service_ends() {
    let dir = TempDir::new();
    let sockets = dir.path().join("hypr").join(SIGNATURE);
    std::fs::create_dir_all(&sockets).unwrap();
    let (listener, _waiting) = crowded(&sockets.join(".socket.sock"));
    let env = Env::default()
        .with("XDG_RUNTIME_DIR", dir.path().to_str().unwrap())
        .with("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE);
    let hyprland = Hyprland::start(&env, &logger().0, noop_waker());
    hyprland.dispatch("first");
    hyprland.activate_workspace("2");
    assert!(goes_on(&env));
    drop(hyprland);
    assert!(goes_on(&env));
    listener.accept().unwrap();
    listener.set_nonblocking(true).unwrap();
    read_request(&listener, "j/status").write_all(b"{\"configProvider\": \"lua\"}").unwrap();
    drop(read_request(&listener, "dispatch first"));
    drop(read_request(&listener, "dispatch hl.dsp.focus({ workspace = \"2\" })"));
}
