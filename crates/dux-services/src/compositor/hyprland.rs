//! The workspaces, monitors and windows of Hyprland.
//!
//! Ported from src/wayland/hyprland/ipc of dux-qt-runtime (LGPL-3.0-only). The C++ runtime goes on while it waits for
//! an answer, and sorts out what happened in between. Here events wait until the answer has been dealt with, though
//! nothing else does. They may then tell what it already said, but the last of them is never older than the answer.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::{RecvFlags, SendFlags, recv, send};
use serde_json::Value;

use super::{fields, int, text};
use crate::env::Env;
use crate::io::{Io, Source};
use crate::log;
use crate::log::{Category, DEFAULT, Level, Logger};
use crate::model::{Key, Model, ModelEvent};
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::variant::VariantMap;
use crate::worker::{
    Connection, Following, Stream, Tasks, Waits, Worker, connect_now, follow, is_behind, line, start_waiting,
};

const IPC: Category = Category::new("quickshell.hyprland.ipc", Level::Warning);
const EVENTS: Category = Category::new("quickshell.hyprland.ipc.events", Level::Warning);

const TIMEOUT: Duration = Duration::from_secs(30);
/// Between attempts to connect while Hyprland is behind with those that came before.
const RETRY: (Duration, Duration) = (Duration::from_millis(5), Duration::from_millis(100));

/// An event as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HyprlandMessage {
    pub name: String,
    pub data: String,
}

impl HyprlandMessage {
    /// The arguments, of which only the last may contain commas. Missing ones are empty.
    pub fn parse(&self, count: usize) -> Vec<&str> {
        let mut arguments: Vec<&str> = self.data.splitn(count.max(1), ',').collect();
        arguments.resize(count, "");
        arguments
    }
}

named_enum! {
    pub enum WorkspaceType: u8 {
        Normal = 0 => "Normal",
        Special = 1 => "Special",
    }
}

observed! {
    pub struct HyprlandMonitor / HyprlandMonitorChange {
        id / Id: i32 = -1,
        name / Name: String = String::new(),
        description / Description: String = String::new(),
        x / X: i32 = 0,
        y / Y: i32 = 0,
        width / Width: i32 = 0,
        height / Height: i32 = 0,
        scale / Scale: f64 = 0.0,
        active_workspace / ActiveWorkspace: Option<Key> = None,
        /// The special workspace that is open on it.
        special_workspace / SpecialWorkspace: Option<Key> = None,
        focused / Focused: bool = false,
        /// What Hyprland last told about it when asked.
        last_ipc_object / LastIpcObject: VariantMap = VariantMap::new(),
    }
}

observed! {
    pub struct HyprlandWorkspace / HyprlandWorkspaceChange {
        address / Address: String = String::new(),
        id / Id: i32 = -1,
        kind / Type: WorkspaceType = WorkspaceType::Normal,
        name / Name: String = String::new(),
        /// Whether its monitor shows it.
        active / Active: bool = false,
        /// Whether the focused monitor shows it.
        focused / Focused: bool = false,
        /// Whether one of its windows is, unless it is focused.
        urgent / Urgent: bool = false,
        has_fullscreen / HasFullscreen: bool = false,
        monitor / Monitor: Option<Key> = None,
        toplevels / Toplevels: Vec<Key> = Vec::new(),
        /// What Hyprland last told about it when asked.
        last_ipc_object / LastIpcObject: VariantMap = VariantMap::new(),
    }
}

observed! {
    pub struct HyprlandToplevel / HyprlandToplevelChange {
        /// Which the protocol `hyprland-toplevel-mapping-v1` tells of a Wayland toplevel.
        address / Address: u64 = 0,
        title / Title: String = String::new(),
        activated / Activated: bool = false,
        urgent / Urgent: bool = false,
        workspace / Workspace: Option<Key> = None,
        monitor / Monitor: Option<Key> = None,
        /// What Hyprland last told about it when asked.
        last_ipc_object / LastIpcObject: VariantMap = VariantMap::new(),
    }
}

observed! {
    pub struct HyprlandStatus / HyprlandStatusChange {
        /// Whether dispatchers are written in Lua.
        using_lua / UsingLua: bool = false,
        focused_monitor / FocusedMonitor: Option<Key> = None,
        focused_workspace / FocusedWorkspace: Option<Key> = None,
        active_toplevel / ActiveToplevel: Option<Key> = None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum HyprlandEvent {
    Connected,
    Monitor(ModelEvent<HyprlandMonitor>),
    /// They are in the order of their ids.
    Workspace(ModelEvent<HyprlandWorkspace>),
    Toplevel(ModelEvent<HyprlandToplevel>),
    Changed(HyprlandStatusChange),
    /// Comes after what it led to.
    RawEvent(HyprlandMessage),
}

/// The service, until dropped. It connects again when the connection breaks.
pub struct Hyprland {
    paths: Option<Paths>,
    worker: Option<Worker<Service>>,
    events: Receiver<HyprlandEvent>,
}

#[derive(Clone, Debug)]
struct Paths {
    requests: PathBuf,
    events: PathBuf,
}

impl Hyprland {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let paths = find(env, logger);
        let worker = paths.clone().and_then(|paths| {
            let own = logger.clone();
            let init = move |io: &Io, tasks: &Tasks<Service>| Service::new(io, tasks, paths, own, sender);
            start_waiting(env.io(), logger, &IPC, init)
        });
        Self { paths, worker, events }
    }

    pub fn request_socket_path(&self) -> Option<&Path> {
        self.paths.as_ref().map(|paths| &*paths.requests)
    }

    pub fn event_socket_path(&self) -> Option<&Path> {
        self.paths.as_ref().map(|paths| &*paths.events)
    }

    pub fn drain(&self) -> impl Iterator<Item = HyprlandEvent> {
        self.events.try_iter()
    }

    fn run(&self, command: impl FnOnce(&mut Service) + Send + 'static) {
        if let Some(worker) = &self.worker {
            worker.run(command);
        }
    }

    /// Runs a dispatcher.
    pub fn dispatch(&self, request: &str) {
        let request = Request::Dispatch(request.to_owned());
        self.run(move |state| state.ask(request));
    }

    pub fn activate_workspace(&self, name: &str) {
        let request = Request::Activate(name.to_owned());
        self.run(move |state| state.ask(request));
    }

    pub fn refresh_monitors(&self) {
        self.run(|state| state.refresh(Refresh { monitors: Some(false), ..Default::default() }));
    }

    pub fn refresh_workspaces(&self) {
        self.run(|state| state.refresh(Refresh { workspaces: Some(false), ..Default::default() }));
    }

    pub fn refresh_toplevels(&self) {
        self.run(|state| state.refresh(Refresh { toplevels: true, ..Default::default() }));
    }
}

fn find(env: &Env, logger: &Logger) -> Option<Paths> {
    let Some(instance) = env.non_empty("HYPRLAND_INSTANCE_SIGNATURE") else {
        log!(logger, DEFAULT, Warning, "$HYPRLAND_INSTANCE_SIGNATURE is unset. Cannot connect to hyprland.");
        return None;
    };
    let runtime = Path::new(env.get("XDG_RUNTIME_DIR").unwrap_or_default());
    let directories = [runtime.join("hypr").join(instance), Path::new("/tmp/hypr").join(instance)];
    let Some(directory) = directories.into_iter().find(|directory| directory.is_dir()) else {
        log!(logger, DEFAULT, Warning, "Unable to find hyprland socket. Cannot connect to hyprland.");
        return None;
    };
    Some(Paths { requests: directory.join(".socket.sock"), events: directory.join(".socket2.sock") })
}

/// What to ask for. The flags say whether what isn't known yet is added.
#[derive(Default)]
struct Refresh {
    monitors: Option<bool>,
    workspaces: Option<bool>,
    toplevels: bool,
    active_toplevel: bool,
}

impl Refresh {
    fn add(&mut self, wanted: Self) {
        self.monitors = self.monitors.max(wanted.monitors);
        self.workspaces = self.workspaces.max(wanted.workspaces);
        self.toplevels |= wanted.toplevels;
        self.active_toplevel |= wanted.active_toplevel;
    }
}

const EVERYTHING: Refresh =
    Refresh { monitors: Some(true), workspaces: Some(true), toplevels: true, active_toplevel: false };

/// What Hyprland is asked for in a refresh.
#[derive(Clone, Copy)]
enum Query {
    Monitors(bool),
    Workspaces(bool),
    Toplevels,
    ActiveToplevel,
}

impl Query {
    fn text(self) -> &'static str {
        match self {
            Self::Monitors(_) => "j/monitors",
            Self::Workspaces(_) => "j/workspaces",
            Self::Toplevels => "j/clients",
            Self::ActiveToplevel => "j/activewindow",
        }
    }
}

enum Request {
    Status,
    Dispatch(String),
    /// Of the workspace with this name. How to say it is only known once the status is.
    Activate(String),
    /// When its turn comes, its queries take its place, and `Refreshed` after them.
    Refresh(Refresh),
    Query(Query),
    Refreshed,
    /// A query whose answer doesn't count any more. It is waited for all the same, as others wait for theirs, and
    /// Hyprland isn't hung up on.
    Forgotten,
}

struct Service {
    /// Goes on until Hyprland was told everything, even if nobody else needs it any more.
    io: Io,
    tasks: Tasks<Self>,
    paths: Paths,
    logger: Logger,
    events: EventSender<HyprlandEvent>,
    _connection: Option<Connection>,
    _following: Option<Following>,
    /// Whether anything was asked for yet.
    loaded: bool,
    /// Until the events that are there have been dealt with.
    waiting: Option<Refresh>,
    /// In order. Hyprland takes one after the other.
    requests: VecDeque<Request>,
    asked: Option<(Request, Exchange)>,
    /// Those of the refresh so far. They only count together, so that nobody sees half of it.
    answers: Vec<(Query, String)>,
    /// Events since a refresh has begun, or since connecting, which wait for its end.
    held: Option<Vec<HyprlandMessage>>,
    /// Since 0.57, events have the addresses of workspaces where they had their names.
    workspace_addresses: bool,
    monitors: Model<HyprlandMonitor>,
    workspaces: Model<HyprlandWorkspace>,
    toplevels: Model<HyprlandToplevel>,
    status: HyprlandStatus,
    known: (Model<HyprlandMonitor>, Model<HyprlandWorkspace>, Model<HyprlandToplevel>, HyprlandStatus),
}

/// Of a window, as events and answers have it.
fn window_address(text: &str) -> Option<u64> {
    u64::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

/// Of a workspace. Before 0.57 it only had an id.
fn workspace_address(object: &Value) -> String {
    match text(&object["address"]) {
        "" => int(&object["id"]).to_string(),
        address => address.to_owned(),
    }
}

fn message(data: &[u8]) -> io::Result<Option<(usize, HyprlandMessage)>> {
    Ok(line(data)?.map(|(length, line)| {
        let (name, data) = line.split_once(">>").unwrap_or((&line, ""));
        (length, HyprlandMessage { name: name.into(), data: data.into() })
    }))
}

impl Service {
    fn new(io: &Io, tasks: &Tasks<Self>, paths: Paths, logger: Logger, events: EventSender<HyprlandEvent>) -> Self {
        let mut service = Self {
            io: io.clone(),
            tasks: tasks.clone(),
            paths,
            logger,
            events,
            _connection: None,
            _following: None,
            loaded: false,
            waiting: None,
            requests: VecDeque::new(),
            asked: None,
            answers: Vec::new(),
            held: None,
            workspace_addresses: false,
            monitors: Model::default(),
            workspaces: Model::default(),
            toplevels: Model::default(),
            status: HyprlandStatus::default(),
            known: Default::default(),
        };
        service.ask(Request::Status);
        service
    }

    fn listen(&mut self) {
        let peer = Stream::new(self.paths.events.clone(), message);
        match follow(&self.io, &self.tasks, peer, None, Self::opened, Self::receive, Self::closed) {
            Ok(following) => self._following = Some(following),
            Err(error) => log!(self.logger, IPC, Critical, "Could not start: {error}"),
        }
    }

    fn opened(&mut self, connection: Connection) {
        log!(self.logger, IPC, Info, "Hyprland event socket connected.");
        self._connection = Some(connection);
        self.loaded = true;
        // What came over the last connection is older than what is asked for now.
        self.forget_refreshes();
        for message in self.held.take().unwrap_or_default() {
            self.heed(message);
        }
        self.held = Some(Vec::new());
        // After connecting, so that no event is missed.
        self.refresh(Refresh { active_toplevel: true, ..EVERYTHING });
        self.events.send(HyprlandEvent::Connected);
    }

    fn closed(&mut self, error: &io::Error, was_open: bool) {
        self._connection = None;
        if was_open {
            log!(self.logger, IPC, Warning, "Hyprland event socket disconnected: {error}");
        } else if self.loaded {
            log!(self.logger, IPC, Debug, "Unable to reconnect to hyprland event socket: {error}");
        } else {
            log!(self.logger, DEFAULT, Warning, "Unable to connect to hyprland event socket: {error}");
            self.loaded = true;
            self.refresh(EVERYTHING);
        }
    }

    /// Runs after each event, and many of them change nothing.
    fn settle(&mut self) {
        let is_touched = self.monitors.is_touched() || self.workspaces.is_touched() || self.toplevels.is_touched();
        if !is_touched && self.status == self.known.3 {
            return;
        }
        let status = &mut self.status;
        let focused = status.focused_monitor.and_then(|key| self.monitors.get(key));
        status.focused_workspace = focused.and_then(|monitor| monitor.active_workspace);
        // What stays the same is left alone, or it would be compared.
        self.monitors.each(|key, mut monitor| {
            let focused = status.focused_monitor == Some(key);
            if monitor.focused != focused {
                monitor.focused = focused;
            }
        });
        self.toplevels.each(|key, mut toplevel| {
            let activated = status.active_toplevel == Some(key);
            let shown = toplevel.workspace.is_some() && toplevel.workspace == status.focused_workspace;
            if toplevel.urgent && (activated != toplevel.activated || shown) {
                toplevel.urgent = false;
            }
            if toplevel.activated != activated {
                toplevel.activated = activated;
            }
            let workspace = toplevel.workspace.and_then(|workspace| self.workspaces.get(workspace));
            let monitor = workspace.and_then(|workspace| workspace.monitor);
            if toplevel.monitor != monitor {
                toplevel.monitor = monitor;
            }
        });
        self.workspaces.each(|key, mut workspace| {
            let monitor = workspace.monitor.and_then(|monitor| self.monitors.get(monitor));
            let active = monitor.is_some_and(|monitor| monitor.active_workspace == Some(key));
            let focused = status.focused_workspace == Some(key);
            let mut toplevels = workspace.toplevels.iter().filter_map(|key| self.toplevels.get(*key));
            let urgent = toplevels.any(|toplevel| toplevel.urgent);
            if (workspace.active, workspace.focused, workspace.urgent) != (active, focused, urgent) {
                (workspace.active, workspace.focused, workspace.urgent) = (active, focused, urgent);
            }
        });

        let monitors = self.known.0.update(&mut self.monitors);
        let workspaces = self.known.1.update(&mut self.workspaces);
        let toplevels = self.known.2.update(&mut self.toplevels);
        let status = self.known.3.changes_to(&self.status);
        self.known.3 = self.status.clone();
        let events = &self.events;
        let monitor = |event| _ = events.send(HyprlandEvent::Monitor(event));
        let workspace = |event| _ = events.send(HyprlandEvent::Workspace(event));
        let toplevel = |event| _ = events.send(HyprlandEvent::Toplevel(event));
        monitors.added.into_iter().for_each(monitor);
        workspaces.added.into_iter().for_each(workspace);
        toplevels.added.into_iter().for_each(toplevel);
        monitors.changed.into_iter().for_each(monitor);
        workspaces.changed.into_iter().for_each(workspace);
        toplevels.changed.into_iter().for_each(toplevel);
        status.into_iter().for_each(|change| _ = events.send(HyprlandEvent::Changed(change)));
        monitors.removed.into_iter().for_each(monitor);
        workspaces.removed.into_iter().for_each(workspace);
        toplevels.removed.into_iter().for_each(toplevel);
    }

    fn ask(&mut self, request: Request) {
        self.requests.push_back(request);
        if self.asked.is_none() {
            self.go_on();
        }
    }

    /// Goes on with the request that is under way, and with those after it until there is something to wait for.
    fn go_on(&mut self) {
        while let Some((request, mut exchange)) = self.asked.take().or_else(|| self.next_request()) {
            let is_status = matches!(request, Request::Status);
            match exchange.go_on(&self.paths.requests) {
                Ok(None) => {
                    self.asked = Some((request, exchange));
                    return;
                }
                Ok(Some(answer)) => self.answered(request, answer),
                Err(error) => {
                    log!(self.logger, IPC, Warning, "Error making request: {error} request: {}", exchange.request);
                }
            }
            if is_status {
                self.tasks.run(Self::listen);
            }
        }
    }

    fn next_request(&mut self) -> Option<(Request, Exchange)> {
        loop {
            let (request, text) = match self.requests.pop_front()? {
                Request::Status => (Request::Status, "j/status".to_owned()),
                Request::Dispatch(request) => {
                    let text = format!("dispatch {request}");
                    (Request::Dispatch(request), text)
                }
                Request::Activate(name) => {
                    self.requests.push_front(Request::Dispatch(self.activation(&name)));
                    continue;
                }
                Request::Refresh(wanted) => {
                    self.begin_refresh(wanted);
                    continue;
                }
                Request::Query(query) => (Request::Query(query), query.text().to_owned()),
                Request::Refreshed => {
                    self.end_refresh();
                    continue;
                }
                Request::Forgotten => continue,
            };
            log!(self.logger, IPC, Debug, "Making request: {text}");
            return Some((request, Exchange::new(text)));
        }
    }

    fn answered(&mut self, request: Request, answer: String) {
        match request {
            Request::Status => {
                let status: Option<Value> = serde_json::from_str(&answer).ok();
                self.status.using_lua = status.is_some_and(|status| status["configProvider"] == "lua");
                self.settle();
            }
            Request::Dispatch(request) if answer != "ok" => {
                log!(self.logger, IPC, Warning, "Dispatch request {request} failed with error {answer}");
            }
            Request::Query(query) => self.answers.push((query, answer)),
            _ => {}
        }
    }

    fn activation(&self, name: &str) -> String {
        if self.status.using_lua {
            let name = name.replace('\\', "\\\\").replace('"', "\\\"");
            format!("hl.dsp.focus({{ workspace = \"{name}\" }})")
        } else {
            format!("workspace {name}")
        }
    }

    /// Nothing if the answer is no list, which must not count as an empty one.
    fn list(&self, request: &str, answer: &str) -> Option<Vec<Value>> {
        let list = serde_json::from_str(answer);
        if let Err(error) = &list {
            log!(self.logger, IPC, Warning, "Ignoring unparseable {request} response: {error}");
        }
        list.ok()
    }

    /// Asks once the events that are waiting have been dealt with, for all that was wanted until then. That joins what
    /// was wanted before, but never overtakes a dispatcher.
    fn refresh(&mut self, wanted: Refresh) {
        if let Some(waiting) = &mut self.waiting {
            waiting.add(wanted);
            return;
        }
        self.waiting = Some(wanted);
        self.tasks.run(|state| {
            let wanted = state.waiting.take().unwrap_or_default();
            match state.requests.back_mut() {
                Some(Request::Refresh(last)) => last.add(wanted),
                _ => state.ask(Request::Refresh(wanted)),
            }
        });
    }

    fn forget_refreshes(&mut self) {
        self.requests.retain(|r| matches!(r, Request::Status | Request::Dispatch(_) | Request::Activate(_)));
        if let Some((request @ Request::Query(_), _)) = &mut self.asked {
            *request = Request::Forgotten;
        }
        self.answers.clear();
    }

    fn begin_refresh(&mut self, wanted: Refresh) {
        let Refresh { monitors, workspaces, toplevels, active_toplevel } = wanted;
        self.held.get_or_insert_default();
        let queries = [
            monitors.map(Query::Monitors),
            workspaces.map(Query::Workspaces),
            toplevels.then_some(Query::Toplevels),
            active_toplevel.then_some(Query::ActiveToplevel),
        ];
        self.requests.push_front(Request::Refreshed);
        for query in queries.into_iter().flatten().rev() {
            self.requests.push_front(Request::Query(query));
        }
    }

    fn end_refresh(&mut self) {
        for (query, answer) in std::mem::take(&mut self.answers) {
            match query {
                Query::Monitors(can_create) => self.update_monitors(&answer, can_create),
                Query::Workspaces(can_create) => self.update_workspaces(&answer, can_create),
                Query::Toplevels => self.update_toplevels(&answer),
                Query::ActiveToplevel => self.update_active_toplevel(&answer),
            }
        }
        self.settle();
        for message in self.held.take().unwrap_or_default() {
            self.heed(message);
        }
    }

    fn workspace_at(&self, address: &str) -> Option<Key> {
        self.workspaces.find(|workspace| !address.is_empty() && workspace.address == address)
    }

    fn find_workspace(&self, name: &str, address: &str) -> Option<Key> {
        self.workspace_at(address).or_else(|| self.workspaces.find(|workspace| workspace.name == name))
    }

    /// Hyprland often refers to things before it tells of them.
    fn workspace(&mut self, name: &str, address: &str) -> Key {
        self.find_workspace(name, address).unwrap_or_else(|| self.add_workspace(name, address))
    }

    fn add_workspace(&mut self, name: &str, address: &str) -> Key {
        let id = address.parse().unwrap_or(-1);
        let workspace = HyprlandWorkspace { address: address.into(), id, name: name.into(), ..Default::default() };
        let key = self.workspaces.push(workspace);
        self.workspaces.sort_in(key, |workspace| workspace.id);
        key
    }

    fn set_address(&mut self, key: Key, address: &str) {
        if let Some(workspace) = self.workspaces.get_mut(key) {
            workspace.address = address.into();
            workspace.id = address.parse().unwrap_or(-1);
        }
        self.workspaces.resort(key, |workspace| workspace.id);
    }

    /// Of the workspace that an event only has the name of, or so it was before 0.57.
    fn event_workspace(&self, name: &str) -> Option<Key> {
        self.find_workspace(name, if self.workspace_addresses { name } else { "" })
    }

    fn monitor_named(&self, name: &str) -> Option<Key> {
        self.monitors.find(|monitor| monitor.name == name)
    }

    fn monitor(&mut self, name: &str, id: i32) -> Key {
        self.monitor_named(name)
            .unwrap_or_else(|| self.monitors.push(HyprlandMonitor { id, name: name.to_owned(), ..Default::default() }))
    }

    fn toplevel_at(&self, address: u64) -> Option<Key> {
        self.toplevels.find(|toplevel| toplevel.address == address)
    }

    fn toplevel(&mut self, address: u64) -> Key {
        self.toplevel_at(address)
            .unwrap_or_else(|| self.toplevels.push(HyprlandToplevel { address, ..Default::default() }))
    }

    /// Shows a workspace on a monitor, where it then is.
    fn show_workspace(&mut self, monitor: Key, workspace: Option<Key>, special: bool) {
        let Some(shown) = self.monitors.get_mut(monitor) else { return };
        let shown = if special { &mut shown.special_workspace } else { &mut shown.active_workspace };
        if *shown == workspace {
            return;
        }
        *shown = workspace;
        if let Some(workspace) = workspace.and_then(|key| self.workspaces.get_mut(key)) {
            workspace.monitor = Some(monitor);
        }
    }

    fn move_toplevel(&mut self, toplevel: Key, workspace: Option<Key>) {
        for (key, other) in self.workspaces.values_mut() {
            if Some(key) != workspace {
                other.toplevels.retain(|key| *key != toplevel);
            } else if !other.toplevels.contains(&toplevel) {
                other.toplevels.push(toplevel);
            }
        }
        if let Some(toplevel) = self.toplevels.get_mut(toplevel) {
            toplevel.workspace = workspace;
        }
    }

    fn remove_monitor(&mut self, key: Key) {
        self.monitors.remove(key);
        self.status.focused_monitor.take_if(|focused| *focused == key);
        for (_, workspace) in self.workspaces.values_mut() {
            workspace.monitor.take_if(|monitor| *monitor == key);
        }
    }

    fn remove_workspace(&mut self, key: Key) {
        self.workspaces.remove(key);
        for (_, monitor) in self.monitors.values_mut() {
            monitor.active_workspace.take_if(|workspace| *workspace == key);
            monitor.special_workspace.take_if(|workspace| *workspace == key);
        }
        for (_, toplevel) in self.toplevels.values_mut() {
            toplevel.workspace.take_if(|workspace| *workspace == key);
        }
    }

    fn remove_toplevel(&mut self, key: Key) {
        self.move_toplevel(key, None);
        self.toplevels.remove(key);
        self.status.active_toplevel.take_if(|active| *active == key);
    }

    fn update_monitors(&mut self, answer: &str, can_create: bool) {
        let Some(list) = self.list("j/monitors", answer) else { return };
        let mut listed = Vec::new();
        for object in list {
            let name = text(&object["name"]);
            let key = match self.monitor_named(name) {
                Some(key) => key,
                None if can_create => self.monitor(name, -1),
                None => continue,
            };
            listed.push(key);
            let mut workspace = |object: &Value| match text(&object["name"]) {
                "" => None,
                name => Some(self.workspace(name, &workspace_address(object))),
            };
            let (active, special) = (workspace(&object["activeWorkspace"]), workspace(&object["specialWorkspace"]));
            if let Some(monitor) = self.monitors.get_mut(key) {
                monitor.id = int(&object["id"]);
                monitor.description = text(&object["description"]).into();
                monitor.x = int(&object["x"]);
                monitor.y = int(&object["y"]);
                monitor.width = int(&object["width"]);
                monitor.height = int(&object["height"]);
                monitor.scale = object["scale"].as_f64().unwrap_or_default();
                monitor.last_ipc_object = fields(&object);
            }
            self.show_workspace(key, active, false);
            self.show_workspace(key, special, true);
            if object["focused"] == true {
                self.status.focused_monitor = Some(key);
            }
        }
        self.monitors.keys_except(&listed).into_iter().for_each(|key| self.remove_monitor(key));
    }

    fn update_workspaces(&mut self, answer: &str, can_create: bool) {
        let Some(list) = self.list("j/workspaces", answer) else { return };
        let mut listed = Vec::new();
        for object in list {
            self.workspace_addresses = object.get("address").is_some();
            let (address, name) = (workspace_address(&object), text(&object["name"]));
            // By its name only if nothing else is known of it yet.
            let nameless = |workspace: &HyprlandWorkspace| workspace.address.is_empty() && workspace.name == name;
            let key = match self.workspace_at(&address).or_else(|| self.workspaces.find(nameless)) {
                Some(key) => key,
                None if can_create => self.add_workspace(name, &address),
                None => continue,
            };
            listed.push(key);
            self.set_address(key, &address);
            let monitor = match text(&object["monitor"]) {
                "" => None,
                name => Some(self.monitor(name, int(&object["monitorID"]))),
            };
            let Some(workspace) = self.workspaces.get_mut(key) else { continue };
            workspace.monitor = monitor.or(workspace.monitor);
            let special = match object.get("type") {
                Some(kind) => kind == "special",
                None => name.starts_with("special:"),
            };
            workspace.kind = if special { WorkspaceType::Special } else { WorkspaceType::Normal };
            workspace.has_fullscreen = object["hasfullscreen"] == true;
            workspace.last_ipc_object = fields(&object);
        }
        if can_create {
            self.workspaces.keys_except(&listed).into_iter().for_each(|key| self.remove_workspace(key));
        }
    }

    fn update_toplevels(&mut self, answer: &str) {
        let Some(list) = self.list("j/clients", answer) else { return };
        let mut listed = Vec::new();
        for object in list {
            let Some(address) = window_address(text(&object["address"])) else {
                log!(self.logger, IPC, Warning, "Invalid address in j/clients entry: {object}");
                continue;
            };
            let key = self.toplevel(address);
            listed.push(key);
            let workspace = &object["workspace"];
            let workspace = self.workspace(text(&workspace["name"]), &workspace_address(workspace));
            self.move_toplevel(key, Some(workspace));
            if let Some(toplevel) = self.toplevels.get_mut(key) {
                toplevel.title = text(&object["title"]).into();
                toplevel.last_ipc_object = fields(&object);
            }
        }
        self.toplevels.keys_except(&listed).into_iter().for_each(|key| self.remove_toplevel(key));
    }

    fn update_active_toplevel(&mut self, answer: &str) {
        match serde_json::from_str::<Value>(answer) {
            // The object is empty when no window has the focus.
            Ok(object) => {
                self.status.active_toplevel =
                    window_address(text(&object["address"])).and_then(|address| self.toplevel_at(address));
            }
            Err(error) => log!(self.logger, IPC, Warning, "Ignoring unparseable j/activewindow response: {error}"),
        }
    }

    fn receive(&mut self, message: HyprlandMessage) {
        log!(self.logger, EVENTS, Debug, "Received event: {} {}", message.name, message.data);
        match &mut self.held {
            Some(held) => held.push(message),
            None => self.heed(message),
        }
    }

    fn heed(&mut self, message: HyprlandMessage) {
        self.apply(&message);
        self.settle();
        self.events.send(HyprlandEvent::RawEvent(message));
    }

    fn untracked(&self, message: &HyprlandMessage) {
        log!(
            self.logger,
            IPC,
            Warning,
            "Got {} for something which was not previously tracked: {}",
            message.name,
            message.data
        );
    }

    fn apply(&mut self, message: &HyprlandMessage) {
        let (two, three) = (message.parse(2), message.parse(3));
        let window = window_address(two[0]);
        match &*message.name {
            "configreloaded" => self.refresh(EVERYTHING),
            "monitoraddedv2" => {
                let key = self.monitor(three[1], -1);
                if let Some(monitor) = self.monitors.get_mut(key) {
                    monitor.id = three[0].parse().unwrap_or_default();
                    monitor.description = three[2].into();
                }
                // Even if it was known, as the focus may have changed.
                self.refresh(Refresh { monitors: Some(false), ..Default::default() });
            }
            "monitorremoved" => match self.monitor_named(&message.data) {
                Some(key) => self.remove_monitor(key),
                None => self.untracked(message),
            },
            "createworkspacev2" => match self.find_workspace(two[1], two[0]) {
                Some(key) => {
                    self.set_address(key, two[0]);
                    if let Some(workspace) = self.workspaces.get_mut(key) {
                        workspace.name = two[1].into();
                    }
                }
                None => {
                    self.add_workspace(two[1], two[0]);
                    self.refresh(Refresh { workspaces: Some(false), ..Default::default() });
                }
            },
            "destroyworkspacev2" => match self.workspace_at(two[0]) {
                Some(key) => {
                    self.remove_workspace(key);
                    // When a monitor is removed, a workspace comes and goes, and no event tells which one follows.
                    if self.monitors.iter().any(|(_, monitor)| monitor.active_workspace.is_none()) {
                        self.refresh(Refresh { monitors: Some(false), ..Default::default() });
                    }
                }
                None => self.untracked(message),
            },
            "focusedmon" => {
                let workspace = if two[1] == "?" { None } else { self.event_workspace(two[1]) };
                let monitor = self.monitor(two[0], -1);
                self.status.focused_monitor = Some(monitor);
                self.show_workspace(monitor, workspace, false);
            }
            "workspacev2" => {
                if let Some(monitor) = self.status.focused_monitor {
                    let workspace = self.workspace(two[1], two[0]);
                    self.show_workspace(monitor, Some(workspace), false);
                }
            }
            "activespecialv2" => {
                let monitor = self.monitor(three[2], -1);
                let workspace = if three[1].is_empty() { None } else { Some(self.workspace(three[1], three[0])) };
                self.show_workspace(monitor, workspace, true);
            }
            "moveworkspacev2" => {
                let workspace = self.workspace(three[1], three[0]);
                let monitor = self.monitor(three[2], -1);
                if let Some(workspace) = self.workspaces.get_mut(workspace) {
                    workspace.monitor = Some(monitor);
                }
            }
            "renameworkspace" => {
                if let Some(workspace) = self.workspace_at(two[0]).and_then(|key| self.workspaces.get_mut(key)) {
                    workspace.name = two[1].into();
                }
            }
            "changeworkspaceid" => {
                let Some(key) = self.workspace_at(two[0]) else { return };
                self.set_address(key, two[1]);
                // It is named after its id unless it was renamed.
                if let Some(workspace) = self.workspaces.get_mut(key)
                    && workspace.name == two[0]
                {
                    workspace.name = two[1].into();
                }
            }
            "fullscreen" => {
                let focused = self.status.focused_monitor.and_then(|key| self.monitors.get(key)?.active_workspace);
                if let Some(workspace) = focused.and_then(|key| self.workspaces.get_mut(key)) {
                    workspace.has_fullscreen = message.data == "1";
                }
                // It may also have been a window that moved to another workspace.
                self.refresh(Refresh { workspaces: Some(false), ..Default::default() });
            }
            "openwindow" => {
                let arguments = message.parse(4);
                let Some(address) = window else { return };
                let Some(workspace) = self.event_workspace(arguments[1]) else {
                    self.untracked(message);
                    return;
                };
                let key = self.toplevel(address);
                self.move_toplevel(key, Some(workspace));
                if let Some(toplevel) = self.toplevels.get_mut(key) {
                    toplevel.title = arguments[3].into();
                }
            }
            "closewindow" => match window.and_then(|address| self.toplevel_at(address)) {
                Some(key) => self.remove_toplevel(key),
                None => self.untracked(message),
            },
            "movewindowv2" => {
                let key = window.and_then(|address| self.toplevel_at(address));
                match (key, self.find_workspace(three[2], three[1])) {
                    (Some(key), Some(workspace)) => self.move_toplevel(key, Some(workspace)),
                    _ => self.untracked(message),
                }
            }
            // Windows that aren't shown may have a title, and are never closed, so they aren't added here.
            "windowtitlev2" => {
                let key = window.and_then(|address| self.toplevel_at(address));
                if let Some(toplevel) = key.and_then(|key| self.toplevels.get_mut(key)) {
                    toplevel.title = two[1].into();
                }
            }
            "activewindowv2" => {
                if let Some(address) = window {
                    self.status.active_toplevel = Some(self.toplevel(address));
                }
            }
            "urgent" => {
                if let Some(address) = window {
                    // It may come before the window.
                    let key = self.toplevel(address);
                    if let Some(toplevel) = self.toplevels.get_mut(key) {
                        toplevel.urgent = true;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Source for Service {
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.asked.as_ref()?.1.socket.as_ref().map(AsFd::as_fd)
    }

    fn writes(&self) -> bool {
        self.asked.as_ref().is_some_and(|(_, exchange)| !exchange.is_sent())
    }

    fn due(&self) -> Option<Instant> {
        self.asked.as_ref().map(|(_, exchange)| exchange.due())
    }

    fn run(&mut self, ready: bool) -> bool {
        if ready || self.due().is_some_and(|due| due <= Instant::now()) {
            self.go_on();
        }
        self.asked.is_some()
    }
}

impl Waits for Service {
    /// What Hyprland was told to do before is still done. It must not be hung up on until it has answered, as since
    /// 0.57 it doesn't read what somebody who is gone has sent.
    fn leave(&mut self) {
        (self._connection, self._following, self.waiting, self.held) = Default::default();
        self.forget_refreshes();
    }
}

/// A request on a connection of its own, which Hyprland closes after its answer. Nothing here waits. All of it has one
/// deadline, so that an answer that trickles in cannot hold up later events for ever.
struct Exchange {
    request: String,
    sent: usize,
    answer: Vec<u8>,
    /// Nothing while Hyprland is behind with those that came before.
    socket: Option<UnixStream>,
    deadline: Instant,
    /// When to connect again, and how long to wait after that.
    retry: (Instant, Duration),
}

impl Exchange {
    fn new(request: String) -> Self {
        let now = Instant::now();
        let (deadline, retry) = (now + TIMEOUT, (now, RETRY.0));
        Self { request, sent: 0, answer: Vec::new(), socket: None, deadline, retry }
    }

    fn is_sent(&self) -> bool {
        self.sent == self.request.len()
    }

    fn due(&self) -> Instant {
        if self.socket.is_some() { self.deadline } else { self.retry.0.min(self.deadline) }
    }

    /// Does what can be done now. The answer, once it is whole.
    fn go_on(&mut self, path: &Path) -> io::Result<Option<String>> {
        let now = Instant::now();
        if now >= self.deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let socket = match &self.socket {
            Some(socket) => socket,
            None => {
                let connected = connect_now(path);
                if is_behind(&connected) {
                    let delay = self.retry.1;
                    self.retry = (now + delay, (delay * 2).min(RETRY.1));
                    return Ok(None);
                }
                self.socket.insert(connected?)
            }
        };
        if self.sent < self.request.len() {
            // The answer takes a while in any case.
            return send_some(socket, &self.request.as_bytes()[self.sent..]).map(|count| {
                self.sent += count;
                None
            });
        }
        let mut chunk = [0; 1 << 14];
        // One that never stops sending must not keep others waiting.
        for _ in 0..64 {
            match recv(socket, &mut chunk, RecvFlags::DONTWAIT) {
                Ok((_, 0)) => return Ok(Some(String::from_utf8_lossy(&self.answer).into_owned())),
                Ok((_, count)) => self.answer.extend_from_slice(&chunk[..count]),
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }
}

/// As much as there is room for.
fn send_some(socket: &UnixStream, bytes: &[u8]) -> io::Result<usize> {
    match send(socket, bytes, SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
        Err(Errno::AGAIN | Errno::INTR) => Ok(0),
        sent => Ok(sent?),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// What was held back for its answer would wait for ever.
    #[test]
    fn an_answer_that_never_ends_is_given_up() {
        let (ours, mut hyprland) = UnixStream::pair().unwrap();
        let request = Exchange::new(String::new());
        let mut request = Exchange { socket: Some(ours), deadline: Instant::now(), ..request };
        hyprland.write_all(b"part").unwrap();
        assert_eq!(request.go_on(Path::new("")).unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn only_the_last_argument_has_commas() {
        let parse = |data: &str, count| {
            let message = HyprlandMessage { name: String::new(), data: data.into() };
            message.parse(count).join("|")
        };
        assert_eq!(parse("a,b,c,d", 2), "a|b,c,d");
        assert_eq!(parse("a", 3), "a||");
        assert_eq!(parse("", 1), "");
        assert_eq!(parse("a,,", 3), "a||");
        assert_eq!(parse("a", 0), "");
    }

    #[test]
    fn addresses() {
        assert_eq!(window_address("0xaaab12"), Some(0xaa_ab12));
        assert_eq!(window_address("55d"), Some(0x55d));
        assert_eq!(window_address(""), None);
        assert_eq!(window_address(","), None);
    }
}
