//! What the host does for one worker.
//!
//! Ported from `src/sandbox/sandbox.cpp` of the C++ dux-qt-runtime.

use std::collections::BTreeMap;
use std::os::fd::OwnedFd;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::fs::{MemfdFlags, SeekFrom, memfd_create, seek};
use rustix::io::{Errno, ioctl_fionbio, read, retry_on_intr};
use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use serde_json::{Map, Value, json};

use super::hub::{Link, TOO_MUCH};
use super::outbox;
use super::{
    Event, MAX_NAME, MAX_PENDING, MAX_PENDING_BYTES, Order, RemoteFunction, RemoteTarget, SpawnOptions, Start,
};
use crate::channel::{Channel, Closed, Message, Rate, Stream};
use crate::follow::{Copy, Follower};
use crate::launch::{LaunchRequest, MAX_TASKS, is_host_program, limits_enforced, plan};
use crate::process::{InputState, MAX_QUEUED, ProcessEvent, Processes, Streams};
use crate::proxy::Proxy;
use crate::reactor::{Interest, Key, Owner, Reactor, Scope, Timer, Watched, What};
use crate::server::{Disconnected, Server, ServerEvent, Settings};
use crate::spawn;
use crate::window::Gpu;

// Which part of the host something belongs to.
const MAIN: u8 = 0;
const CONTROL: u8 = 1;
const SERVER: u8 = 2;
const PROCESSES: u8 = 3;
const PROXY: u8 = 4;

/// What a worker may send before it is taken to be flooding.
const RATE: Rate = Rate { bytes: 16 << 20, messages: 4000, values: 256 << 10 };
const MAX_LOG_LINE: usize = 2048;
/// What a worker can have logged at once, and how much of that comes back each second: some 40 MB in a day. The logs are in
/// memory on most systems, and only end with the shell.
const LOG_ROOM: usize = 1 << 20;
const LOG_BACK_PER_SECOND: u64 = 512;
/// What a line takes besides its text: the time, where it is from, and the work.
const LOG_LINE: usize = 128;
/// Once all is used up nothing is logged before this much is back, so that what is left isn't a line here and there.
const LOG_ENOUGH: usize = 64 << 10;
/// What is over that isn't logged. With more than this it isn't even read before the second is over.
const MAX_PRINTED_PER_SECOND: usize = 4 << 20;
/// What is read at once of what it prints.
const CHUNK: usize = 16 << 10;
const MAX_TARGETS: usize = 16;
/// Some may be reserved.
const MAX_LISTED: usize = 64;
const MAX_TARGET_NAME: usize = 64;
const MAX_FUNCTIONS: usize = 64;
const MAX_PARAMETERS: usize = 10;
/// A lost connection usually means that the process is on its way out, and its exit and last output say more than the
/// connection does. So it gets this long for them.
const SOON: Duration = Duration::from_millis(500);
/// How often one that is over is looked at for what it has still said. That ends sooner, as the system keeps little of
/// it, unless something else has its connection.
const LAST_TURNS: usize = 4096;
/// Orders that are done at once.
const TURN_ORDERS: usize = 16;

/// All it takes to start a worker, made by the one who wants it.
pub struct Parts {
    command: Command,
    config: Message,
    /// What both are made from, for a worker that can write somewhere. They are made again right before it starts: another
    /// one could change what is there until then.
    again: Option<(LaunchRequest, Value)>,
    /// What it can write of the host's.
    writes: Vec<PathBuf>,
    /// It is on the host's network.
    network: bool,
    /// Its ends, and what it starts as.
    files: Vec<OwnedFd>,
    control: OwnedFd,
    display: OwnedFd,
    proxy: Option<OwnedFd>,
    settings: Settings,
    policy: Policy,
}

/// What it may ask for.
struct Policy {
    host_processes: bool,
    host_programs: Vec<String>,
    network_hosts: Vec<String>,
    targets: bool,
    targets_policy: u64,
    reserved: Vec<String>,
}

impl Policy {
    /// Of those a worker has, the ones it may have.
    fn allow(&self, listed: &[RemoteTarget]) -> Vec<RemoteTarget> {
        let allowed = listed.iter().filter(|target| !self.reserved.contains(&target.name));
        allowed.take(MAX_TARGETS).cloned().collect()
    }
}

/// Of the wire's messages.
fn message(value: Value) -> Message {
    match value {
        Value::Object(object) => Message::Json(object),
        _ => Message::Json(Map::new()),
    }
}

/// Bubblewrap with its arguments, and what the worker is told at first.
fn prepare(request: &LaunchRequest, gpu: Option<&Gpu>, context: &Value) -> Result<(Command, Message), String> {
    let plan = plan(request, gpu.map(|gpu| &*gpu.node))?;
    let config = message(json!({
        "t": "config",
        "entry": request.entry,
        "readPaths": plan.read_paths,
        "writePaths": plan.write_paths,
        "fifoPaths": plan.fifo_paths,
        "dataPaths": plan.data_paths,
        "network": request.network,
        "memoryLimit": request.memory_limit,
        // Where no systemd scope counts its processes, the worker limits itself.
        "taskLimit": if limits_enforced() { 0 } else { MAX_TASKS },
        "hostProcesses": request.host_processes,
        "hostPrograms": request.host_programs,
        "proxy": !request.network_hosts.is_empty(),
        "gpu": gpu.map(|gpu| gpu.device),
        "context": context,
    }));
    let mut command = Command::new(plan.program);
    command.args(plan.arguments).stdin(Stdio::null());
    Ok((command, config))
}

impl Parts {
    /// An error if the worker can't be confined as asked.
    pub fn of(start: Start) -> Result<Self, String> {
        let Start {
            mut request,
            context,
            gpu,
            screens,
            keyboard,
            scale,
            windows_hidden,
            ipc_targets,
            reserved_targets,
        } = start;
        let gpu = gpu.filter(|_| !request.software_renderer);
        if request.network {
            request.network_hosts.clear();
        }
        let (command, config) = prepare(&request, gpu.as_ref(), &context)?;
        let proxied = !request.network_hosts.is_empty();

        let pair = |what: &str| {
            socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)
                .map_err(|error| format!("could not create the {what} socket: {error}"))
        };
        let (control, its_control) = pair("control")?;
        let (display, its_display) = pair("display")?;
        let mut files = vec![its_control, its_display, program().map_err(|e| format!("no memory for a program: {e}"))?];
        let proxy = if proxied { Some(pair("proxy")?) } else { None };
        let proxy = proxy.map(|(ours, its)| {
            files.push(its);
            ours
        });

        let given = request.write_paths.iter().chain(&request.home);
        let writes: Vec<_> = given.flat_map(|path| [Some(path.clone()), path.canonicalize().ok()]).flatten().collect();
        let again = (!writes.is_empty()).then(|| (request.clone(), context));
        let (layer_surfaces, network) = (request.layer_surfaces, request.network);
        let settings = Settings { gpu, layer_surfaces, screens, keyboard, scale, windows_hidden };
        let policy = Policy {
            host_processes: request.host_processes,
            host_programs: request.host_programs,
            network_hosts: request.network_hosts,
            targets: ipc_targets,
            targets_policy: 0,
            reserved: reserved_targets,
        };
        Ok(Self { command, config, again, writes, network, files, control, display, proxy, settings, policy })
    }
}

/// The small program, as a file that bubblewrap reads.
fn program() -> std::io::Result<OwnedFd> {
    let file = memfd_create("dux-qt-worker", MemfdFlags::CLOEXEC)?;
    let mut bytes = crate::program::bytes();
    while !bytes.is_empty() {
        bytes = &bytes[retry_on_intr(|| rustix::io::write(&file, bytes))?..];
    }
    seek(&file, SeekFrom::Start(0))?;
    Ok(file)
}

/// A call the worker waits for, by the host's own number.
struct Call {
    /// What the worker calls it.
    its: u64,
    bytes: usize,
    /// For one that asks for a program.
    program: Option<Program>,
}

#[derive(Default)]
struct Program {
    streams: Streams,
    runs: bool,
    /// What came for it before it runs.
    input: Vec<u8>,
    input_ends: bool,
    paused: bool,
}

pub struct Session {
    link: Arc<Link>,
    policy: Policy,
    /// Bubblewrap, until it is over and nobody has to know any more.
    process: Option<(Child, Watched<OwnedFd>)>,
    /// The first process in the sandbox, until it is over. The system ends it a moment after bubblewrap, and all others with
    /// it before it is gone itself.
    within: Vec<Watched<OwnedFd>>,
    writes: Vec<PathBuf>,
    scope: Scope,
    /// Keeps what the worker sees of the system as it is.
    follower: Option<Follower>,
    output: Option<Watched<OwnedFd>>,
    lines: Lines,
    /// When more of its output is read.
    print_later: Timer,
    channel: Option<Channel>,
    server: Option<Server>,
    proxy: Option<Proxy>,
    processes: Processes,
    calls: BTreeMap<u64, Call>,
    last_call: u64,
    /// The last it has listed, for when the shell changes what it may have.
    targets: Option<Vec<RemoteTarget>>,
    soon: Timer,
    /// Why it ends when that is over.
    reason: String,
    /// Why it couldn't start, in its own words.
    error: Option<String>,
    confined: bool,
    ready: bool,
    /// Nothing is read of it while the user interface has enough to take.
    held: bool,
    last_turns: usize,
    over: bool,
}

impl Session {
    pub fn start(reactor: &Reactor, link: Arc<Link>, parts: Parts) -> Result<Self, String> {
        let Parts { mut command, mut config, again, writes, network, files, control, display, proxy, settings, policy } =
            parts;
        if let Some((request, context)) = again {
            (command, config) = prepare(&request, settings.gpu.as_ref(), &context)?;
        }
        let scope = |part| reactor.scope(Owner { worker: link.number, part });
        let failed = |error: std::io::Error| format!("the sandbox could not be set up: {error}");

        let mut channel = Channel::new(&scope(CONTROL), control, Some(RATE)).map_err(failed)?;
        let server = Server::new(scope(SERVER), display, settings).map_err(failed)?;
        let hosts = policy.network_hosts.clone();
        let proxy = proxy.map(|ours| Proxy::new(scope(PROXY), ours, hosts)).transpose().map_err(failed)?;
        let main = scope(MAIN);
        let (output, its_output) = pipe_with(PipeFlags::CLOEXEC).map_err(|error| failed(error.into()))?;
        ioctl_fionbio(&output, true).map_err(|error| failed(error.into()))?;
        let output = main.watch(output, Interest::READ).map_err(failed)?;

        command.stdout(its_output.try_clone().map_err(failed)?).stderr(its_output);
        let child = spawn::worker(command, files).map_err(|error| format!("bubblewrap failed to start: {error}"))?;
        let pid = child.id();
        // Nobody has waited for it, so the number is still its own.
        let process = watch(&main, child).map_err(failed)?;
        link.push(Event::Started { pid }, 0);

        // Without it the worker has the time zone and the name servers of now.
        let name_servers = if network { Copy::name_servers() } else { None };
        let follower = Follower::new(&main, Copy::time_zone().into_iter().chain(name_servers).collect()).ok();
        let (soon, print_later) = (main.timer(), main.timer());
        let told = channel.send(&config);
        let mut session = Self {
            link: link.clone(),
            policy,
            process: Some(process),
            within: Vec::new(),
            writes,
            follower,
            scope: main,
            output: Some(output),
            lines: Lines::default(),
            print_later,
            channel: Some(channel),
            server: Some(server),
            proxy,
            processes: Processes::new(scope(PROCESSES)),
            calls: BTreeMap::new(),
            last_call: 0,
            targets: None,
            soon,
            reason: String::new(),
            error: None,
            confined: false,
            ready: false,
            held: false,
            last_turns: 0,
            over: false,
        };
        // If the connection is gone, the end of the process says why.
        if matches!(told, Ok(false)) {
            session.end(-1, "what the worker is to be told is too long".into());
        }
        Ok(session)
    }

    /// The last of it: everything is taken away at once, and only what was started has yet to end.
    pub fn end(&mut self, code: i32, error: String) {
        if std::mem::replace(&mut self.over, true) {
            return;
        }
        self.look_within();
        // Killing bubblewrap takes the worker's pid namespace, and everything in it, with it.
        if let Some((child, _)) = &mut self.process {
            let _ = child.kill();
        }
        self.link.push(Event::Ended { code, error }, 0);
        self.calls.clear();
        self.soon.set(None);
        self.print_later.set(None);
        self.processes.stop_all();
        self.output = None;
        self.channel = None;
        self.proxy = None;
        self.server = None;
        self.follower = None;
    }

    /// Once, and while bubblewrap is there: nobody knows them after that.
    fn look_within(&mut self) {
        let Some((child, _)) = self.process.as_ref().filter(|_| self.within.is_empty()) else { return };
        let list = std::fs::read_to_string(format!("/proc/{0}/task/{0}/children", child.id())).unwrap_or_default();
        let numbers = list.split_whitespace().filter_map(|number| Pid::from_raw(number.parse().ok()?));
        let files = numbers.filter_map(|number| pidfd_open(number, PidfdFlags::empty()).ok());
        self.within = files.filter_map(|file| self.scope.watch(file, Interest::READ).ok()).collect();
    }

    /// Whether something of this one may still run, and can change what the other is to be shown.
    pub fn is_in_the_way_of(&self, other: &Parts) -> bool {
        let runs = self.process.is_some() || !self.within.is_empty();
        self.over
            && runs
            && self
                .writes
                .iter()
                .any(|own| other.writes.iter().any(|path| own.starts_with(path) || path.starts_with(own)))
    }

    fn end_soon(&mut self, reason: String) {
        if self.reason.is_empty() && !self.over {
            self.reason = reason;
            self.soon.set(Some(Instant::now() + SOON));
        }
    }

    /// After each turn. Whether nothing is left to look after.
    pub fn settle(&mut self) -> bool {
        if self.over {
            return self.process.is_none() && self.within.is_empty() && self.processes.is_empty();
        }
        let held = self.link.is_full();
        if held != self.held {
            self.held = held;
            let output = self.wait_for_output();
            let channel = self.channel.as_mut().map_or(Ok(()), |channel| channel.hold(held));
            let server = self.server.as_mut().map_or(Ok(()), |server| server.hold(held));
            if let Err(error) = output.and(channel).and(server) {
                self.end(-1, format!("the sandbox can't look after the worker: {error}"));
            }
        }
        false
    }

    fn wait_for_output(&mut self) -> std::io::Result<()> {
        let Some(output) = &mut self.output else { return Ok(()) };
        let later = self.lines.until();
        self.print_later.set(later);
        output.wait_for(if self.held || later.is_some() { Interest::NONE } else { Interest::READ })
    }

    pub fn happened(&mut self, part: u8, key: Key, what: What) {
        match part {
            CONTROL => self.channel_ready(what),
            SERVER => self.with_server(|server, events| server.happened(key, what, events)),
            PROCESSES => {
                let mut events = Vec::new();
                self.processes.happened(key, what, &mut events);
                self.of_processes(events);
            }
            PROXY => {
                if let Some(proxy) = &mut self.proxy {
                    proxy.happened(key, what);
                }
            }
            _ if key == self.soon.key() => {
                let reason = std::mem::take(&mut self.reason);
                self.end(-1, reason);
            }
            _ if self.process.as_ref().is_some_and(|(_, ended)| ended.key() == key) => self.ended(),
            _ if self.within.iter().any(|ended| ended.key() == key) => self.within.retain(|ended| ended.key() != key),
            _ if self.follower.as_ref().is_some_and(|follower| follower.key() == key) => {
                if self.follower.as_ref().is_some_and(|follower| follower.happened().is_err()) {
                    self.follower = None;
                }
            }
            _ if key == self.print_later.key() => {
                if self.wait_for_output().is_err() {
                    self.output = None;
                }
            }
            _ => drop(self.print()),
        }
    }

    /// The process is over, which comes again and again until it isn't watched any more.
    fn ended(&mut self) {
        let Some((child, _)) = &mut self.process else { return };
        // It waits for nothing by now.
        let status = child.wait();
        if !self.over && self.last_turns < LAST_TURNS {
            self.last_turns += 1;
            let printed = self.print();
            if self.listen() || printed {
                return;
            }
        }
        self.process = None;
        if self.over {
            return;
        }
        self.lines.last().into_iter().for_each(|line| self.log(line));
        let code = status.as_ref().ok().and_then(|status| status.code());
        let error = match code {
            // A worker that said why it could not start has the better words.
            _ if self.error.is_some() => self.error.take().unwrap_or_default(),
            Some(0) => String::new(),
            Some(code) => format!("the worker exited with code {code}"),
            None => "the worker crashed".into(),
        };
        let signal = status.ok().and_then(|status| status.signal());
        self.end(code.or(signal).unwrap_or(-1), error);
    }

    /// The next of what it said before it ended. False if there is no more.
    fn listen(&mut self) -> bool {
        let Some(channel) = &mut self.channel else { return false };
        let _ = channel.hold(false);
        match channel.take() {
            Ok(Some((message, bytes))) => self.told(message, bytes),
            Ok(None) => {}
            Err(_) => self.channel = None,
        }
        self.channel.is_some()
    }

    /// Some of what it printed. False if there was nothing.
    fn print(&mut self) -> bool {
        let Some(output) = &self.output else { return false };
        let mut bytes = [0; CHUNK];
        match retry_on_intr(|| read(&**output, &mut bytes)) {
            Ok(count) if count > 0 => {
                for line in self.lines.add(&bytes[..count]) {
                    self.log(line);
                }
                if self.lines.until().is_some() && self.wait_for_output().is_err() {
                    self.output = None;
                }
                return true;
            }
            Err(Errno::AGAIN) => {}
            _ => self.output = None,
        }
        false
    }

    fn log(&self, line: String) {
        let bytes = line.len();
        self.link.push(Event::Log(line), bytes);
    }

    fn channel_ready(&mut self, what: What) {
        let Some(channel) = &mut self.channel else { return };
        if matches!(what, What::Ready { writable: true, .. }) {
            match channel.flush() {
                Ok(true) => self.processes.hold(false),
                Ok(false) => {}
                Err(closed) => return self.lost(closed),
            }
        }
        // What it said before it hung up still counts, so it is read up to there.
        match channel.take() {
            Ok(Some((message, bytes))) => self.told(message, bytes),
            Ok(None) => {}
            Err(closed) => self.lost(closed),
        }
    }

    fn lost(&mut self, closed: Closed) {
        self.channel = None;
        match closed {
            Closed::Gone => self.end_soon("the worker closed its connection to the shell".into()),
            Closed::Broken(reason) => self.end(-1, format!("the worker sent or left the shell {reason}")),
        }
    }

    /// False for one that is too long.
    fn send(&mut self, message: &Message) -> bool {
        let Some(channel) = &mut self.channel else { return true };
        match channel.send(message) {
            Ok(false) => return false,
            Ok(true) if channel.queued() > MAX_QUEUED => self.processes.hold(true),
            // All is gone with this one, so nothing tells of it later.
            Ok(true) if channel.queued() == 0 => self.processes.hold(false),
            Ok(true) => {}
            Err(closed) => self.lost(closed),
        }
        true
    }

    fn tell(&mut self, value: Value) {
        if !self.send(&message(value)) {
            self.log("the shell had a message for it that is too long".into());
        }
    }

    fn with_server(&mut self, run: impl FnOnce(&mut Server, &mut Vec<ServerEvent>) -> Result<(), Disconnected>) {
        let Some(server) = &mut self.server else { return };
        let mut events = Vec::new();
        let result = run(server, &mut events);
        for event in events {
            match event {
                ServerEvent::Window(event) => {
                    let bytes = outbox::bytes(&event);
                    self.link.push(Event::Window(event), bytes);
                }
                ServerEvent::Copied(text) => {
                    let bytes = text.len();
                    self.link.push(Event::Copied(text), bytes);
                }
            }
        }
        if let Err(Disconnected(reason)) = result {
            self.server = None;
            let what = "the worker's display connection was closed";
            self.end_soon(if reason.is_empty() { what.into() } else { format!("{what}: {reason}") });
        }
    }

    /// What the user interface wants.
    pub fn orders(&mut self) {
        for _ in 0..TURN_ORDERS {
            // Looked at before each, as the shell may let go of it at any time. Told to nobody then.
            if self.link.is_over() {
                return self.end(-1, TOO_MUCH.into());
            }
            let Some(order) = self.link.next() else { return };
            if !self.over {
                self.order(order);
            }
        }
        self.link.go_on();
    }

    fn order(&mut self, order: Order) {
        match order {
            Order::Send { name, data } => self.tell(json!({ "t": "message", "name": name, "data": data })),
            Order::Context(data) => self.tell(json!({ "t": "context", "data": data })),
            Order::Answer { call, result } => {
                let Some(its) = self.close(call) else { return };
                self.reply(its, result);
            }
            Order::Spawn { call, options } => self.spawn(call, options),
            Order::CallTarget { target, function, arguments } => self.tell(json!({
                "t": "ipc.call", "target": target, "function": function, "arguments": arguments,
            })),
            Order::Targets { policy, allowed, reserved } => {
                (self.policy.targets, self.policy.reserved) = (allowed, reserved);
                self.policy.targets_policy = policy;
                self.tell_targets();
            }
            Order::Window(order) => self.with_server(|server, events| server.order(order, events)),
            Order::Presented { surface, commit } => self.with_server(|server, _| server.presented(surface, commit)),
            Order::Refused { reason } => self.end(-1, format!("the worker's windows can't be shown: {reason}")),
            Order::WindowsHidden(hidden) => {
                self.with_server(|server, events| server.set_windows_hidden(hidden, events));
            }
            Order::Keyboard(keyboard) => self.with_server(|server, _| server.set_keyboard(keyboard)),
            Order::ClipboardChanged => self.with_server(|server, _| server.clipboard_changed()),
            Order::Screens(screens) => self.with_server(|server, _| server.set_screens(screens)),
        }
    }

    /// The worker's number for a call that is over. A program that runs for it has no one left to run for.
    fn close(&mut self, call: u64) -> Option<u64> {
        let Call { its, program, .. } = self.calls.remove(&call)?;
        if program.is_some_and(|program| program.runs) {
            self.processes.stop(call);
        }
        Some(its)
    }

    fn reply(&mut self, its: u64, result: Result<Value, String>) {
        let reply = match result {
            Ok(result) => json!({ "t": "reply", "id": its, "ok": true, "result": result }),
            Err(error) => json!({ "t": "reply", "id": its, "ok": false, "error": error }),
        };
        if !self.send(&message(reply)) {
            self.tell(json!({ "t": "reply", "id": its, "ok": false, "error": "the answer is too long" }));
        }
    }

    /// Answers a call that the user interface knows of.
    fn answer(&mut self, call: u64, result: Result<Value, String>) {
        let Some(its) = self.close(call) else { return };
        let error = result.as_ref().err().cloned();
        self.reply(its, result);
        self.link.push(Event::Answered { call, error }, 0);
    }

    fn spawn(&mut self, call: u64, options: SpawnOptions) {
        let Some(asked) = self.calls.get_mut(&call) else { return };
        let Some(program) = asked.program.as_mut().filter(|program| !program.runs) else {
            return self.answer(call, Err("not a program to run".into()));
        };
        let detached = options.detached;
        if let Err(error) = self.processes.spawn(call, options, program.streams) {
            return self.answer(call, Err(error));
        }
        if detached {
            return self.answer(call, Ok(json!({ "detached": true })));
        }
        program.runs = true;
        let (input, ends, paused) = (std::mem::take(&mut program.input), program.input_ends, program.paused);
        asked.bytes -= input.len();
        let mut events = Vec::new();
        if !input.is_empty() {
            self.processes.write(call, &input, &mut events);
        }
        if ends {
            self.processes.end_input(call);
        }
        if paused {
            self.processes.pause(call, true);
        }
        self.of_processes(events);
    }

    fn of_processes(&mut self, events: Vec<ProcessEvent>) {
        for event in events {
            let its = |call: &u64| self.calls.get(call).map(|call| call.its);
            match event {
                // Nobody waits for what came of a call that was answered some other way.
                ProcessEvent::Started { call, pid } => {
                    let Some(its) = its(&call) else { continue };
                    self.tell(json!({ "t": "proc.started", "id": its, "pid": pid }));
                }
                ProcessEvent::Input { call, state } => {
                    let Some(its) = its(&call) else { continue };
                    let (wanted, closed) = (state == InputState::Wanted, state == InputState::Closed);
                    self.tell(json!({ "t": "proc.input", "id": its, "wanted": wanted, "closed": closed }));
                }
                ProcessEvent::Output { call, stream, bytes } => {
                    let Some(call) = its(&call) else { continue };
                    self.send(&Message::Bytes { call, stream, bytes });
                }
                ProcessEvent::Finished { call, result } => {
                    let result = result.map(
                        |end| json!({ "exitCode": end.exit_code, "crashed": end.crashed, "timedOut": end.timed_out }),
                    );
                    self.answer(call, result);
                }
                ProcessEvent::TrackedEnded { call } => self.link.push(Event::TrackedEnded { call }, 0),
            }
        }
    }

    /// What the worker said. Nothing in it is to be trusted.
    fn told(&mut self, message: Message, bytes: usize) {
        let mut object = match message {
            Message::Json(object) => object,
            Message::Bytes { call, stream: Stream::Input, bytes } => return self.program_input(call, &bytes),
            Message::Bytes { .. } => return,
        };
        let id = object.get("id").and_then(Value::as_u64);
        let mut take = |name: &str| object.remove(name).unwrap_or_default();
        let Value::String(kind) = take("t") else { return };
        match kind.as_str() {
            "call" => {
                let (name, arguments) = (take("name"), take("args"));
                self.called(id, name, arguments, bytes);
            }
            "message" => {
                if let Value::String(name) = take("name")
                    && is_name(&name)
                {
                    self.link.push(Event::Message { name, data: take("data") }, bytes);
                }
            }
            "proc.eof" | "proc.pause" | "proc.signal" | "proc.forget" => {
                let paused = take("paused").as_bool().unwrap_or(false);
                let signal = take("signal").as_i64().and_then(|signal| signal.try_into().ok()).unwrap_or(0);
                self.program_order(id, &kind, paused, signal);
            }
            "ipc.targets" => {
                self.targets = Some(targets(&take("targets")));
                self.tell_targets();
            }
            "hello" if !self.confined => {
                // The worker sends it before any of its QML runs. A later one changes nothing.
                self.confined = true;
                self.look_within();
                if let Some((child, _)) = &self.process {
                    self.processes.set_worker(child.id());
                }
                let landlock = take("landlock").as_u64().and_then(|version| version.try_into().ok()).unwrap_or(0);
                self.link.push(Event::Confined { landlock }, 0);
            }
            "ready" if !self.ready => {
                self.ready = true;
                self.link.push(Event::Ready, 0);
            }
            // The first says what the others come from.
            "error" if self.error.is_none() => {
                if let Value::String(error) = take("message") {
                    self.error = reason(&error);
                }
            }
            _ => {}
        }
    }

    fn tell_targets(&self) {
        let Some(listed) = self.targets.as_ref().filter(|_| self.policy.targets) else { return };
        let targets = self.policy.allow(listed);
        let functions = targets.iter().flat_map(|target| &target.functions);
        let bytes = functions.map(|function| (1 + function.arguments.len()) * 2 * MAX_TARGET_NAME).sum();
        self.link.push(Event::Targets { policy: self.policy.targets_policy, targets }, bytes);
    }

    fn find(&self, its: u64) -> Option<u64> {
        // Few are open at a time.
        self.calls.iter().find(|(_, call)| call.its == its).map(|(number, _)| *number)
    }

    fn pending_bytes(&self) -> usize {
        self.calls.values().map(|call| call.bytes).sum()
    }

    fn called(&mut self, its: Option<u64>, name: Value, arguments: Value, bytes: usize) {
        let its = its.filter(|its| self.find(*its).is_none());
        let (Some(its), Value::String(name)) = (its, name) else {
            return self.end(-1, "the worker sent a malformed call".into());
        };
        if !is_name(&name) {
            return self.end(-1, "the worker sent a malformed call".into());
        }
        if self.calls.len() >= MAX_PENDING || self.pending_bytes() + bytes > MAX_PENDING_BYTES {
            return self.reply(its, Err("too many pending requests".into()));
        }
        let mut program = None;
        if name == "process" {
            // The worker keeps to these by itself, unless its code makes the call directly.
            if !self.policy.host_processes
                || !is_host_program(&self.policy.host_programs, &texts(&arguments["command"]))
            {
                return self.reply(its, Err("not a program the shell runs for this worker".into()));
            }
            // Which streams to carry is the worker's to say: it only gets less by asking for less.
            let wants = |name: &str| arguments[name].as_bool().unwrap_or(false);
            let streams = Streams { input: wants("stdin"), output: wants("stdout"), errors: wants("stderr") };
            program = Some(Program { streams, ..Program::default() });
        }
        self.last_call += 1;
        let call = self.last_call;
        self.calls.insert(call, Call { its, bytes, program });
        self.link.push(Event::Call { call, name, arguments }, bytes);
    }

    fn program_input(&mut self, its: u64, bytes: &[u8]) {
        let Some(call) = self.find(its) else { return };
        let all = self.pending_bytes();
        let Some(asked) = self.calls.get_mut(&call) else { return };
        let Some(program) = &mut asked.program else { return };
        if program.runs {
            let mut events = Vec::new();
            self.processes.write(call, bytes, &mut events);
            self.of_processes(events);
        } else if all + bytes.len() > MAX_PENDING_BYTES {
            self.answer(call, Err("too much input".into()));
        } else if !program.input_ends {
            program.input.extend_from_slice(bytes);
            asked.bytes += bytes.len();
        }
    }

    fn program_order(&mut self, its: Option<u64>, kind: &str, paused: bool, signal: i32) {
        let Some(call) = its.and_then(|its| self.find(its)) else { return };
        let Some(program) = self.calls.get_mut(&call).and_then(|call| call.program.as_mut()) else { return };
        let ends = [libc::SIGHUP, libc::SIGINT, libc::SIGTERM, libc::SIGKILL].contains(&signal);
        match kind {
            "proc.eof" if program.runs => self.processes.end_input(call),
            "proc.eof" => program.input_ends = true,
            "proc.pause" if program.runs => self.processes.pause(call, paused),
            "proc.pause" => program.paused = paused,
            "proc.signal" if program.runs => self.processes.signal(call, signal),
            // The worker dropped its `Process`. The call stays open until the program is gone.
            "proc.forget" if program.runs => self.processes.stop(call),
            "proc.signal" if !ends => {}
            _ => self.answer(call, Err("stopped before it was started".into())),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Only if something went wrong, as otherwise its end is waited for before this.
        if let Some((child, _)) = &mut self.process {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn watch(scope: &Scope, mut child: Child) -> std::io::Result<(Child, Watched<OwnedFd>)> {
    let ended = pidfd_open(Pid::from_child(&child), PidfdFlags::empty()).map_err(Into::into);
    match ended.and_then(|ended| scope.watch(ended, Interest::READ)) {
        Ok(ended) => Ok((child, ended)),
        Err(error) => {
            // Without this to tell its end it would never be looked after.
            let _ = child.kill();
            let _ = child.wait();
            Err(error)
        }
    }
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME * 4 && name.encode_utf16().count() <= MAX_NAME
}

/// Of a list, one that isn't text as nothing.
fn texts(list: &Value) -> Vec<String> {
    let texts = list.as_array().into_iter().flatten();
    texts.map(|text| text.as_str().unwrap_or_default().to_owned()).collect()
}

/// What a worker says its IPC targets are, kept to names and sizes that are safe to list.
fn targets(list: &Value) -> Vec<RemoteTarget> {
    let fits = |name: &str, first: &[u8], others: &[u8]| {
        let is = |byte: u8, more: &[u8]| byte.is_ascii_alphabetic() || more.contains(&byte);
        name.len() <= MAX_TARGET_NAME
            && name.bytes().next().is_some_and(|byte| is(byte, first))
            && name.bytes().all(|byte| is(byte, others) || byte.is_ascii_digit())
    };
    let name = |value: &Value| value.as_str().filter(|name| fits(name, b"", b"_.-")).map(str::to_owned);
    // The name of an argument and of its type, as QML has them.
    let word = |text: &str| fits(text, b"_$", b"_$").then(|| text.to_owned());
    let argument = |value: &Value| {
        let (name, kind) = value.as_str()?.split_once(": ")?;
        Some((word(name)?, word(kind)?))
    };
    let function = |value: &Value| {
        let arguments = value["arguments"].as_array().map_or(&[][..], Vec::as_slice);
        // Without one of its arguments a function could not be called as it is listed.
        let all = || arguments.iter().map(argument).collect::<Option<_>>();
        Some(RemoteFunction {
            name: name(&value["name"])?,
            arguments: if arguments.len() <= MAX_PARAMETERS { all()? } else { return None },
        })
    };
    let target = |value: &Value| {
        let functions = value["functions"].as_array().into_iter().flatten().filter_map(function);
        Some(RemoteTarget { name: name(&value["name"])?, functions: functions.take(MAX_FUNCTIONS).collect() })
    };
    list.as_array().into_iter().flatten().filter_map(target).take(MAX_LISTED).collect()
}

/// What a worker says, without the characters that a terminal acts on: they could change what the shell printed, or set the
/// clipboard.
fn printable(text: &str) -> String {
    let shown = |c: char| if c.is_control() && c != '\t' { c.escape_default().collect() } else { String::from(c) };
    text.chars().map(shown).collect()
}

/// Why a worker says it can't start, if it does say something. Further lines are set in, or they would pass for messages of
/// the shell.
fn reason(text: &str) -> Option<String> {
    let text: String = text.trim().chars().take(MAX_LOG_LINE).collect();
    (!text.is_empty()).then(|| text.lines().map(printable).collect::<Vec<_>>().join("\n  "))
}

/// What a worker prints, in lines that are not too long, and not too many.
#[derive(Default)]
struct Lines {
    rest: Vec<u8>,
    second: Option<Instant>,
    bytes: usize,
    /// Of the room in the log, as of then.
    used: usize,
    then: Option<Instant>,
    is_full: bool,
}

impl Lines {
    fn add(&mut self, bytes: &[u8]) -> Vec<String> {
        self.add_at(bytes, Instant::now())
    }

    fn add_at(&mut self, bytes: &[u8], now: Instant) -> Vec<String> {
        if self.second.is_none_or(|second| now - second >= Duration::from_secs(1)) {
            (self.second, self.bytes) = (Some(now), 0);
        }
        self.bytes += bytes.len();
        let seconds = (now - *self.then.get_or_insert(now)).as_secs();
        if seconds > 0 {
            self.then = self.then.map(|then| then + Duration::from_secs(seconds));
            self.used = self.used.saturating_sub(usize::try_from(seconds * LOG_BACK_PER_SECOND).unwrap_or(usize::MAX));
        }
        self.is_full &= self.used > LOG_ROOM - LOG_ENOUGH;
        if self.is_full {
            return Vec::new();
        }
        let mut lines = Vec::new();
        self.rest.extend_from_slice(bytes);
        let rest = std::mem::take(&mut self.rest);
        let mut from = 0;
        while from < rest.len() {
            let next = &rest[from..];
            let (length, all) = match next.iter().position(|byte| *byte == b'\n') {
                // The rest of a long one is left out.
                Some(end) => (end.min(MAX_LOG_LINE), end + 1),
                None if next.len() >= MAX_LOG_LINE => (MAX_LOG_LINE, MAX_LOG_LINE),
                None => break,
            };
            let line = printable(&String::from_utf8_lossy(&next[..length]));
            self.used += line.len() + LOG_LINE;
            if self.used > LOG_ROOM {
                self.is_full = true;
                lines.push("output dropped: it prints too much".into());
                return lines;
            }
            lines.push(line);
            from += all;
        }
        self.rest = rest[from..].to_vec();
        lines
    }

    /// Until when nothing more is to be read, if it printed far too much.
    fn until(&self) -> Option<Instant> {
        let end = self.second? + Duration::from_secs(1);
        (self.bytes > MAX_PRINTED_PER_SECOND && end > Instant::now()).then_some(end)
    }

    fn last(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.rest);
        (!rest.is_empty()).then(|| printable(&String::from_utf8_lossy(&rest)))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::channel::{read_blocking, write_blocking};
    use crate::host::hub;

    /// A worker that the test plays itself, over the same connection.
    struct Played {
        link: Arc<Link>,
        control: OwnedFd,
        woken: Receiver<()>,
    }

    impl Played {
        fn new() -> Self {
            Self::of("exec sleep 1000", &[])
        }

        fn of(script: &str, writes: &[&str]) -> Self {
            let played = Self::waiting(script, writes);
            assert_eq!(played.told()["t"], "config");
            played
        }

        /// Not yet started, maybe.
        fn waiting(script: &str, writes: &[&str]) -> Self {
            let pair = || socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
            let ((control, its_control), (display, its_display)) = (pair(), pair());
            let mut command = Command::new("sh");
            command.args(["-c", script]).stdin(Stdio::null());
            let parts = Parts {
                command,
                config: message(json!({ "t": "config" })),
                again: None,
                writes: writes.iter().map(PathBuf::from).collect(),
                network: false,
                files: vec![its_control.try_clone().unwrap(), its_display],
                control,
                display,
                proxy: None,
                settings: Settings {
                    gpu: None,
                    layer_surfaces: false,
                    screens: Vec::new(),
                    keyboard: None,
                    scale: 1.,
                    windows_hidden: false,
                },
                policy: Policy {
                    host_processes: true,
                    host_programs: vec!["cat".into()],
                    network_hosts: Vec::new(),
                    targets: false,
                    targets_policy: 0,
                    reserved: Vec::new(),
                },
            };
            let (wake, woken) = mpsc::sync_channel(1);
            let link = hub::add(parts, Arc::new(move || _ = wake.try_send(()))).unwrap();
            Self { link, control: its_control, woken }
        }

        fn says(&self, value: Value) {
            write_blocking(&self.control, &message(value)).unwrap();
        }

        fn calls(&self, id: u64, name: &str, arguments: Value) {
            self.says(json!({ "t": "call", "id": id, "name": name, "args": arguments }));
        }

        fn told(&self) -> Value {
            let Some(Message::Json(object)) = read_blocking(&self.control) else { panic!("nothing was told") };
            Value::Object(object)
        }

        fn until<T>(&self, found: impl Fn(Event) -> Option<T>) -> T {
            loop {
                if let Some(result) = self.link.take().events.into_iter().find_map(&found) {
                    return result;
                }
                self.woken.recv_timeout(Duration::from_secs(20)).expect("nothing happened");
            }
        }

        fn call(&self) -> u64 {
            self.until(|event| if let Event::Call { call, .. } = event { Some(call) } else { None })
        }
    }

    impl Drop for Played {
        fn drop(&mut self) {
            self.link.let_go();
        }
    }

    #[test]
    fn a_program_gets_what_was_written_before_the_shell_allowed_it() {
        let worker = Played::new();
        worker.calls(7, "process", json!({ "command": ["cat"], "stdin": true, "stdout": true }));
        let call = worker.call();
        write_blocking(&worker.control, &Message::Bytes { call: 7, stream: Stream::Input, bytes: b"early".into() });
        worker.says(json!({ "t": "proc.eof", "id": 7 }));
        worker.says(json!({ "t": "message", "name": "written" }));
        worker.until(|event| matches!(event, Event::Message { .. }).then_some(()));
        worker.link.order(Order::Spawn {
            call,
            options: SpawnOptions { command: vec!["cat".into()], ..SpawnOptions::default() },
        });
        let mut output = Vec::new();
        let end = loop {
            match read_blocking(&worker.control).expect("the connection is there") {
                Message::Bytes { call: 7, stream: Stream::Output, bytes } => output.extend(bytes),
                Message::Json(object) if object["t"] == "reply" => break object,
                _ => {}
            }
        };
        assert_eq!((&*output, &end["id"], &end["result"]["exitCode"]), (&b"early"[..], &json!(7), &json!(0)));
        worker.until(|event| matches!(event, Event::Answered { error: None, .. }).then_some(()));
    }

    /// The new one could be shown what the old one puts in the place of a path that was looked at.
    #[test]
    fn a_worker_starts_when_nothing_of_the_last_one_with_its_folder_is_left() {
        let old = Played::of("sleep 1000 & echo $$ $!; wait", &["/a", "/b"]);
        let (first, left) = old.until(|event| {
            let Event::Log(line) = event else { return None };
            let (first, left) = line.split_once(' ')?;
            Some((first.to_owned(), left.parse().ok()?))
        });
        drop(old);
        let new = Played::waiting("exec sleep 1000", &["/b/within"]);
        let end = Instant::now() + Duration::from_secs(20);
        while std::path::Path::new("/proc").join(&first).exists() {
            assert!(Instant::now() < end, "it still runs");
            std::thread::sleep(Duration::from_millis(1));
        }
        let other = Played::of("exec sleep 1000", &["/c"]);
        other.until(|event| matches!(event, Event::Started { .. }).then_some(()));
        assert!(new.link.take().events.is_empty());
        rustix::process::kill_process(Pid::from_raw(left).unwrap(), rustix::process::Signal::KILL).unwrap();
        new.until(|event| matches!(event, Event::Started { .. }).then_some(()));
    }

    #[test]
    fn a_link_made_after_a_worker_was_asked_for_is_seen() {
        if crate::launch::unavailable().is_some() {
            return;
        }
        let base = std::env::temp_dir().canonicalize().unwrap().join(format!("dux-session-{}", std::process::id()));
        let (own, shown) = (base.join("own"), base.join("own/a/shown"));
        for dir in [&shown, &base.join("other/shown")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(base.join("shell.qml"), "").unwrap();
        let request = LaunchRequest {
            entry: base.join("shell.qml"),
            write_paths: vec![own.clone()],
            read_paths: vec![shown],
            ..LaunchRequest::default()
        };
        let start = Start {
            request,
            context: json!({}),
            gpu: None,
            screens: Vec::new(),
            keyboard: None,
            scale: 1.,
            windows_hidden: false,
            ipc_targets: false,
            reserved_targets: Vec::new(),
        };
        let parts = Parts::of(start).unwrap();
        std::fs::rename(own.join("a"), own.join("b")).unwrap();
        std::os::unix::fs::symlink(base.join("other"), own.join("a")).unwrap();
        let (wake, woken) = mpsc::sync_channel(1);
        let link = hub::add(parts, Arc::new(move || _ = wake.try_send(()))).unwrap();
        woken.recv_timeout(Duration::from_secs(20)).unwrap();
        let events = link.take().events;
        assert!(matches!(&events[..], [Event::Ended { error, .. }] if error.contains("link")), "{events:?}");
        link.let_go();
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_worker_is_refused_what_the_shell_does_not_run_and_more_calls_than_it_may_have() {
        let worker = Played::new();
        for command in [json!(["sh", "-c", "id"]), json!(["/tmp/cat"]), json!([]), json!("cat"), json!([5])] {
            worker.calls(1, "process", json!({ "command": command }));
            let reply = worker.told();
            assert_eq!((&reply["id"], &reply["ok"]), (&json!(1), &json!(false)), "{command}");
        }
        for id in 0..=MAX_PENDING as u64 {
            worker.calls(id, "wait", Value::Null);
        }
        assert_eq!(worker.told()["id"], MAX_PENDING);
        // The number of a call that waits can't be given to another one, whose answer it would get.
        worker.calls(3, "again", Value::Null);
        let error = worker.until(|event| if let Event::Ended { error, .. } = event { Some(error) } else { None });
        assert!(error.contains("malformed"), "{error}");
    }

    #[test]
    fn a_worker_lists_only_functions_that_can_be_called_as_listed() {
        let list = json!([
            { "name": "player", "functions": [
                { "name": "play", "arguments": ["url: string", "$at: int"] },
                { "name": "bad\nname", "arguments": [] },
                { "name": "typed", "arguments": ["url: string\nfunction quit()"] },
                { "name": "many", "arguments": vec!["a: int"; MAX_PARAMETERS + 1] },
            ] },
            { "name": "9", "functions": [] },
            7,
        ]);
        let listed = targets(&list);
        let play = RemoteFunction {
            name: "play".into(),
            arguments: vec![("url".into(), "string".into()), ("$at".into(), "int".into())],
        };
        assert_eq!(listed, [RemoteTarget { name: "player".into(), functions: vec![play] }]);
    }

    #[test]
    fn what_a_worker_has_listed_is_told_again_when_the_shell_changes_what_it_may_have() {
        let worker = Played::new();
        let many: Vec<_> = (0..100).map(|number| json!({ "name": format!("t{number}") })).collect();
        // While it may have none.
        worker.says(json!({ "t": "ipc.targets", "targets": many }));
        worker.says(json!({ "t": "message", "name": "listed" }));
        worker.until(|event| {
            assert!(!matches!(event, Event::Targets { .. }));
            matches!(event, Event::Message { .. }).then_some(())
        });
        for (policy, reserved) in [(1, "t0"), (2, "t1")] {
            let reserved = vec![reserved.to_owned()];
            worker.link.order(Order::Targets { policy, allowed: true, reserved: reserved.clone() });
            let names = worker.until(|event| match event {
                Event::Targets { policy: of, targets } if of == policy => {
                    Some(targets.into_iter().map(|target| target.name).collect::<Vec<_>>())
                }
                _ => None,
            });
            assert!(names.len() == MAX_TARGETS && !names.contains(&reserved[0]), "{names:?}");
        }
    }

    #[test]
    fn a_worker_can_not_fill_the_log_of_the_shell() {
        let mut lines = Lines::default();
        assert_eq!(lines.add(b"one\ntw"), ["one"]);
        assert_eq!(lines.add(b"o\n"), ["two"]);
        let long = lines.add(&[b'x'; MAX_LOG_LINE + 5]);
        assert_eq!(long.iter().map(String::len).collect::<Vec<_>>(), [MAX_LOG_LINE]);
        assert_eq!(lines.last().unwrap(), "xxxxx");
        let long = [&[b'x'; MAX_LOG_LINE + 5][..], b"\nnext\n"].concat();
        assert_eq!(lines.add(&long), ["x".repeat(MAX_LOG_LINE), "next".into()]);

        // Empty lines take room as well, and what was dropped is told once.
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut lines = Lines::default();
        let printed: Vec<_> = (0..100).flat_map(|_| lines.add_at(&[b'\n'; 1000], start)).collect();
        assert_eq!(printed.len(), LOG_ROOM / LOG_LINE + 1);
        assert!(printed.last().unwrap().starts_with("output dropped"));
        assert!(lines.add_at(b"too soon\n", after(60)).is_empty());
        assert_eq!(lines.add_at(b"later\n", after(200)), ["later"]);
        let day = (200..86_400).flat_map(|second| lines.add_at(&[b'x'; 4096], after(second)));
        assert!(day.map(|line| line.len() + LOG_LINE).sum::<usize>() < 50_000_000);
    }

    #[test]
    fn a_worker_can_not_give_orders_to_the_terminal_of_the_shell() {
        let mut lines = Lines::default();
        let sets_the_clipboard = b"\x1b]52;c;cm0gLXJm\x07\rall is\twell \xc2\x9b2J\xc3\xa9\n\x1b[2J";
        assert_eq!(lines.add(sets_the_clipboard), ["\\u{1b}]52;c;cm0gLXJm\\u{7}\\rall is\twell \\u{9b}2J\u{e9}"]);
        assert_eq!(lines.last().unwrap(), "\\u{1b}[2J");

        assert_eq!(reason("no such file\n ERROR: \x1b[2J").unwrap(), "no such file\n   ERROR: \\u{1b}[2J");
        assert_eq!(reason("\n"), None, "the shell has words of its own for it");
    }
}
