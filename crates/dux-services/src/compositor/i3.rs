//! The workspaces and monitors of i3 and Sway.
//!
//! Ported from src/x11/i3/ipc of dux-qt-runtime (LGPL-3.0-only).

use std::io::{self, Write};
use std::sync::mpsc::Receiver;

use serde_json::{Value, json};

use super::{fields, int, text};
use crate::env::Env;
use crate::io::Io;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::model::{Key, Model, ModelEvent};
use crate::service::{EventSender, Waker, channel, observed};
use crate::variant::VariantMap;
use crate::worker::{Connection, Following, Stream, Tasks, Worker, follow, start};

const IPC: Category = Category::new("quickshell.I3.ipc", Level::Warning);
const EVENTS: Category = Category::new("quickshell.I3.ipc.events", Level::Warning);

const MAGIC: &[u8; 6] = b"i3-ipc";
/// More than the tree of any desktop.
const MAX_LENGTH: u32 = 1 << 28;
const HEAD: usize = 14;

const RUN_COMMAND: u32 = 0;
const GET_WORKSPACES: u32 = 1;
const SUBSCRIBE: u32 = 2;
const GET_OUTPUTS: u32 = 3;
const WORKSPACE: u32 = 1 << 31;
const OUTPUT: u32 = WORKSPACE | 1;

fn type_name(code: u32) -> Option<&'static str> {
    Some(match code {
        RUN_COMMAND => "run_command",
        GET_WORKSPACES => "get_workspaces",
        SUBSCRIBE => "subscribe",
        GET_OUTPUTS => "get_outputs",
        4 => "get_tree",
        WORKSPACE => "workspace",
        OUTPUT => "output",
        0x8000_0002 => "mode",
        0x8000_0003 => "window",
        0x8000_0004 => "barconfig_update",
        0x8000_0005 => "binding",
        0x8000_0006 => "shutdown",
        0x8000_0007 => "tick",
        0x8000_0014 => "bar_state_update",
        0x8000_0015 => "input",
        _ => return None,
    })
}

/// A message as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct I3Message {
    pub kind: &'static str,
    /// JSON.
    pub data: String,
}

observed! {
    pub struct I3Monitor / I3MonitorChange {
        id / Id: i32 = -1,
        name / Name: String = String::new(),
        power / Power: bool = false,
        active_workspace / ActiveWorkspace: Option<Key> = None,
        x / X: i32 = 0,
        y / Y: i32 = 0,
        width / Width: i32 = 0,
        height / Height: i32 = 0,
        scale / Scale: f64 = 1.0,
        focused / Focused: bool = false,
        /// What the compositor last told about it.
        last_ipc_object / LastIpcObject: VariantMap = VariantMap::new(),
    }
}

observed! {
    pub struct I3Workspace / I3WorkspaceChange {
        id / Id: i32 = -1,
        name / Name: String = String::new(),
        number / Number: i32 = -1,
        urgent / Urgent: bool = false,
        /// Whether its monitor shows it.
        active / Active: bool = false,
        /// Whether the focused monitor shows it.
        focused / Focused: bool = false,
        monitor / Monitor: Option<Key> = None,
        /// What the compositor last told about it.
        last_ipc_object / LastIpcObject: VariantMap = VariantMap::new(),
    }
}

observed! {
    pub struct I3Status / I3StatusChange {
        focused_workspace / FocusedWorkspace: Option<Key> = None,
        focused_monitor / FocusedMonitor: Option<Key> = None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum I3Event {
    Connected,
    Monitor(ModelEvent<I3Monitor>),
    /// They are in the order of their numbers.
    Workspace(ModelEvent<I3Workspace>),
    Changed(I3StatusChange),
    /// Comes after what it led to.
    RawEvent(I3Message),
}

/// The service, until dropped. It connects again when the compositor was restarted.
pub struct I3 {
    socket_path: Option<String>,
    worker: Option<Worker<Service>>,
    events: Receiver<I3Event>,
}

impl I3 {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let socket_path = socket_path(env, logger);
        let worker = socket_path.clone().and_then(|path| {
            let own = logger.clone();
            let init = move |io: &Io, tasks: &Tasks<Service>| {
                let link = Link::new(io, tasks, path, vec!["workspace".into(), "output".into()], own);
                Service {
                    link,
                    events: sender,
                    monitors: Model::default(),
                    workspaces: Model::default(),
                    status: I3Status::default(),
                    is_new: true,
                    known: Default::default(),
                }
            };
            start(env.io(), logger, &IPC, init, Service::settle)
        });
        Self { socket_path, worker, events }
    }

    pub fn socket_path(&self) -> Option<&str> {
        self.socket_path.as_deref()
    }

    pub fn drain(&self) -> impl Iterator<Item = I3Event> {
        self.events.try_iter()
    }

    fn run(&self, command: impl FnOnce(&mut Service) + Send + 'static) {
        if let Some(worker) = &self.worker {
            worker.run(command);
        }
    }

    /// Runs a command of the compositor.
    pub fn dispatch(&self, command: &str) {
        let command = command.to_owned();
        self.run(move |state| state.link.request(RUN_COMMAND, &command));
    }

    pub fn refresh_monitors(&self) {
        self.run(|state| state.link.request(GET_OUTPUTS, ""));
    }

    pub fn refresh_workspaces(&self) {
        self.run(|state| state.link.request(GET_WORKSPACES, ""));
    }

    pub fn activate_workspace(&self, number: i32) {
        self.dispatch(&format!("workspace number {number}"));
    }
}

/// Listens for events of any type, on a connection of its own.
pub struct I3Listener {
    _worker: Option<Worker<Listener>>,
    events: Receiver<I3Message>,
}

impl I3Listener {
    /// The subscriptions are names of event types.
    pub fn start(env: &Env, logger: &Logger, subscriptions: Vec<String>, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let path = if subscriptions.is_empty() { None } else { socket_path(env, logger) };
        let worker = path.and_then(|path| {
            let own = logger.clone();
            let init = move |io: &Io, tasks: &Tasks<Listener>| Listener {
                link: Link::new(io, tasks, path, subscriptions, own),
                events: sender,
            };
            start(env.io(), logger, &IPC, init, |_| {})
        });
        Self { _worker: worker, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = I3Message> {
        self.events.try_iter()
    }
}

fn socket_path(env: &Env, logger: &Logger) -> Option<String> {
    let path = env.non_empty("I3SOCK").or_else(|| {
        log!(logger, IPC, Warning, "$I3SOCK is unset. Trying $SWAYSOCK.");
        env.non_empty("SWAYSOCK")
    });
    if path.is_none() {
        log!(logger, IPC, Warning, "$SWAYSOCK and I3SOCK are unset. Cannot connect to socket.");
    }
    path.map(str::to_owned)
}

struct Link {
    logger: Logger,
    subscriptions: Vec<String>,
    connection: Option<Connection>,
    _following: Option<Following>,
}

trait Linked: Sized + 'static {
    fn link(&mut self) -> &mut Link;
    fn connected(&mut self);
    fn receive(&mut self, code: u32, data: &Value, message: I3Message);

    fn opened(&mut self, connection: Connection) {
        let link = self.link();
        log!(link.logger, IPC, Info, "I3 event socket connected.");
        link.connection = Some(connection);
        let subscriptions = json!(link.subscriptions).to_string();
        link.request(SUBSCRIBE, &subscriptions);
        self.connected();
    }

    fn closed(&mut self, error: &io::Error, was_open: bool) {
        let link = self.link();
        let what = if was_open { "I3 event socket disconnected" } else { "Unable to connect to I3 socket" };
        log!(link.logger, IPC, Warning, "{what}: {error}");
        link.connection = None;
    }
}

impl Link {
    fn new<S: Linked>(io: &Io, tasks: &Tasks<S>, path: String, subscriptions: Vec<String>, logger: Logger) -> Self {
        let received = |state: &mut S, (code, payload): (u32, String)| {
            let logger = &state.link().logger;
            let Some(kind) = type_name(code) else {
                log!(logger, IPC, Warning, "Received unknown event {code:#x}");
                return;
            };
            match serde_json::from_str(&payload) {
                Ok(value) => state.receive(code, &value, I3Message { kind, data: payload }),
                Err(error) => log!(logger, IPC, Warning, "Invalid JSON value: {error}"),
            }
        };
        let peer = Stream::new(path.into(), message);
        let following = follow(io, tasks, peer, None, S::opened, received, S::closed);
        if let Err(error) = &following {
            log!(logger, IPC, Critical, "Could not start: {error}");
        }
        Self { logger, subscriptions, connection: None, _following: following.ok() }
    }

    fn request(&mut self, code: u32, payload: &str) {
        let Some(Connection(socket)) = &mut self.connection else {
            log!(self.logger, EVENTS, Warning, "IPC connection is not open, ignoring request.");
            return;
        };
        let length = u32::try_from(payload.len()).unwrap_or(u32::MAX);
        let message = [MAGIC, &length.to_ne_bytes()[..], &code.to_ne_bytes(), payload.as_bytes()].concat();
        // The follower finds out as well, and connects again.
        if let Err(error) = socket.write_all(&message) {
            log!(self.logger, IPC, Warning, "I3 socket error: {error}");
        }
    }
}

fn message(data: &[u8]) -> io::Result<Option<(usize, (u32, String))>> {
    let Some(head) = data.first_chunk::<HEAD>() else { return Ok(None) };
    let number = |at: usize| u32::from_ne_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let (length, code) = (number(6), number(10));
    if !head.starts_with(MAGIC) || length > MAX_LENGTH {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "No magic sequence found in string."));
    }
    let end = HEAD + length as usize;
    Ok(data.get(HEAD..end).map(|payload| (end, (code, String::from_utf8_lossy(payload).into_owned()))))
}

struct Listener {
    link: Link,
    events: EventSender<I3Message>,
}

impl Linked for Listener {
    fn link(&mut self) -> &mut Link {
        &mut self.link
    }

    fn connected(&mut self) {}

    fn receive(&mut self, _: u32, _: &Value, message: I3Message) {
        self.events.send(message);
    }
}

struct Service {
    link: Link,
    events: EventSender<I3Event>,
    monitors: Model<I3Monitor>,
    workspaces: Model<I3Workspace>,
    status: I3Status,
    /// The next list of workspaces is the first of a connection. The focus may have moved while there was none.
    is_new: bool,
    known: (Model<I3Monitor>, Model<I3Workspace>, I3Status),
}

impl Linked for Service {
    fn link(&mut self) -> &mut Link {
        &mut self.link
    }

    fn connected(&mut self) {
        self.is_new = true;
        // In this order, as a monitor becomes the focused one with its workspace.
        self.link.request(GET_WORKSPACES, "");
        self.link.request(GET_OUTPUTS, "");
        self.events.send(I3Event::Connected);
    }

    fn receive(&mut self, code: u32, data: &Value, message: I3Message) {
        match code {
            WORKSPACE => self.workspace_event(data),
            // i3 doesn't say what changed.
            OUTPUT => self.link.request(GET_OUTPUTS, ""),
            GET_OUTPUTS => self.update_monitors(data),
            GET_WORKSPACES => self.update_workspaces(data),
            RUN_COMMAND => {
                for result in data.as_array().into_iter().flatten() {
                    if result["success"] != true {
                        let error = text(&result["error"]);
                        log!(self.link.logger, IPC, Warning, "Error occurred while running command: {error}");
                    }
                }
            }
            SUBSCRIBE => log!(self.link.logger, IPC, Info, "Connected to IPC"),
            _ => log!(self.link.logger, IPC, Warning, "Unhandled event: {}", message.kind),
        }
        self.settle();
        self.events.send(I3Event::RawEvent(message));
    }
}

impl Service {
    /// Runs after each message and again after each task, and many messages change nothing.
    fn settle(&mut self) {
        if !self.monitors.is_touched() && !self.workspaces.is_touched() && self.status == self.known.2 {
            return;
        }
        let focused = self.status.focused_monitor.and_then(|key| self.monitors.get(key));
        self.status.focused_workspace = focused.and_then(|monitor| monitor.active_workspace);
        // What stays the same is left alone, or it would be compared.
        self.monitors.each(|key, mut monitor| {
            let focused = self.status.focused_monitor == Some(key);
            if monitor.focused != focused {
                monitor.focused = focused;
            }
        });
        self.workspaces.each(|key, mut workspace| {
            let monitor = workspace.monitor.and_then(|monitor| self.monitors.get(monitor));
            let active = monitor.is_some_and(|monitor| monitor.active_workspace == Some(key));
            let focused = self.status.focused_workspace == Some(key);
            if (workspace.active, workspace.focused) != (active, focused) {
                (workspace.active, workspace.focused) = (active, focused);
            }
        });

        let monitors = self.known.0.update(&mut self.monitors);
        let workspaces = self.known.1.update(&mut self.workspaces);
        let status = self.known.2.changes_to(&self.status);
        self.known.2 = self.status.clone();
        let events = &self.events;
        let monitor = |event| _ = events.send(I3Event::Monitor(event));
        let workspace = |event| _ = events.send(I3Event::Workspace(event));
        monitors.added.into_iter().for_each(monitor);
        workspaces.added.into_iter().for_each(workspace);
        monitors.changed.into_iter().for_each(monitor);
        workspaces.changed.into_iter().for_each(workspace);
        status.into_iter().for_each(|change| _ = events.send(I3Event::Changed(change)));
        monitors.removed.into_iter().for_each(monitor);
        workspaces.removed.into_iter().for_each(workspace);
    }

    fn workspace_named(&self, name: &str) -> Option<Key> {
        self.workspaces.find(|workspace| workspace.name == name)
    }

    /// By its id, as an event with a new name comes when it has that already.
    fn workspace_of(&self, data: &Value) -> Option<Key> {
        let id = int(&data["id"]);
        let by_id = self.workspaces.find(|workspace| id != 0 && workspace.id == id);
        by_id.or_else(|| self.workspace_named(text(&data["name"])))
    }

    fn update_workspace(&mut self, key: Option<Key>, data: &Value) -> Key {
        let is_new = key.is_none();
        let key = key.unwrap_or_else(|| self.workspaces.push(I3Workspace::default()));
        let monitor = match text(&data["output"]) {
            "" => None,
            // The compositor may name it before it lists it.
            name => Some(
                self.monitors
                    .find(|monitor| monitor.name == name)
                    .unwrap_or_else(|| self.monitors.push(I3Monitor { name: name.to_owned(), ..Default::default() })),
            ),
        };
        if let Some(workspace) = self.workspaces.get_mut(key) {
            workspace.id = int(&data["id"]);
            workspace.name = text(&data["name"]).to_owned();
            workspace.number = int(&data["num"]);
            workspace.urgent = data["urgent"] == true;
            workspace.monitor = monitor;
            workspace.last_ipc_object = fields(data);
        }
        if is_new {
            self.workspaces.sort_in(key, |workspace| workspace.number);
        } else {
            self.workspaces.resort(key, |workspace| workspace.number);
        }
        key
    }

    fn remove_workspace(&mut self, key: Key) {
        self.workspaces.remove(key);
        for (_, monitor) in self.monitors.values_mut() {
            monitor.active_workspace.take_if(|active| *active == key);
        }
    }

    fn update_workspaces(&mut self, data: &Value) {
        let Some(list) = data.as_array() else { return };
        if std::mem::take(&mut self.is_new) {
            self.status.focused_monitor = None;
        }
        let mut listed = Vec::new();
        for data in list {
            let key = self.update_workspace(self.workspace_named(text(&data["name"])), data);
            listed.push(key);
            let focused = self.status.focused_monitor.and_then(|key| self.monitors.get(key)?.active_workspace);
            if focused.is_none() && data["focused"] == true {
                self.status.focused_monitor = self.workspaces.get(key).and_then(|workspace| workspace.monitor);
                // What it showed before may be another one.
                if let Some(monitor) = self.status.focused_monitor.and_then(|key| self.monitors.get_mut(key)) {
                    monitor.active_workspace = Some(key);
                }
            }
        }
        self.workspaces.keys_except(&listed).into_iter().for_each(|key| self.remove_workspace(key));
    }

    fn update_monitors(&mut self, data: &Value) {
        let Some(list) = data.as_array() else { return };
        let mut listed = Vec::new();
        for data in list {
            let name = text(&data["name"]);
            let key = self.monitors.find(|monitor| monitor.name == name);
            let key = key.unwrap_or_else(|| self.monitors.push(I3Monitor::default()));
            listed.push(key);
            let active = self.workspace_named(text(&data["current_workspace"]));
            let Some(monitor) = self.monitors.get_mut(key) else { continue };
            let rect = &data["rect"];
            *monitor = I3Monitor {
                id: int(&data["id"]),
                name: name.to_owned(),
                power: data["power"] == true,
                active_workspace: active,
                x: int(&rect["x"]),
                y: int(&rect["y"]),
                width: int(&rect["width"]),
                height: int(&rect["height"]),
                scale: data["scale"].as_f64().unwrap_or_default(),
                focused: monitor.focused,
                last_ipc_object: fields(data),
            };
        }
        for key in self.monitors.keys_except(&listed) {
            self.monitors.remove(key);
            self.status.focused_monitor.take_if(|focused| *focused == key);
            for (_, workspace) in self.workspaces.values_mut() {
                workspace.monitor.take_if(|monitor| *monitor == key);
            }
        }
    }

    fn workspace_event(&mut self, data: &Value) {
        let current = &data["current"];
        let change = text(&data["change"]);
        log!(self.link.logger, EVENTS, Debug, "Workspace event {change}: {current}");
        match change {
            "init" if current.is_object() => _ = self.update_workspace(self.workspace_of(current), current),
            "focus" if current.is_object() => {
                let old = &data["old"];
                if let Some(key) = self.workspace_of(old) {
                    self.update_workspace(Some(key), old);
                }
                let key = self.update_workspace(self.workspace_of(current), current);
                let monitor = self.workspaces.get(key).and_then(|workspace| workspace.monitor);
                if let Some(monitor) = monitor {
                    self.status.focused_monitor = Some(monitor);
                    if let Some(monitor) = self.monitors.get_mut(monitor) {
                        monitor.active_workspace = Some(key);
                    }
                }
            }
            "empty" => {
                if let Some(key) = self.workspace_of(current) {
                    self.remove_workspace(key);
                }
            }
            "move" | "rename" | "urgent" => match self.workspace_of(current) {
                Some(key) => _ = self.update_workspace(Some(key), current),
                None => {
                    log!(self.link.logger, IPC, Warning, "Workspace {} doesn't exist", text(&current["name"]));
                }
            },
            "reload" => self.link.request(GET_WORKSPACES, ""),
            _ => {}
        }
    }
}
