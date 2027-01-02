//! The worker's thread that talks to the shell, and the lists it has in common with those who have something to say.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::TcpListener;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::{Notice, ProcessOrder, ProcessReport, ProcessRequest, Request};
use crate::channel::{Channel, Closed, MAX_QUEUED, Message, Stream};
use crate::host::{RemoteTarget, Wake};
use crate::process::{Finished, InputState};
use crate::proxy::ProxyRelay;
use crate::reactor::{Listener, Owner, Reactor, Teller, What};
use crate::relay::{Relay, RelayEvent, Window};

const MAIN: u8 = 0;
const CONTROL: u8 = 1;
const RELAY: u8 = 2;
const PROXY: u8 = 3;
const INPUT: u8 = 4;

/// With more than this to take, the shell has to wait.
const MAX_TO_TAKE: usize = 1 << 20;
/// Of input for a program, in one message.
const PIECE: usize = 256 << 10;
const STACK: usize = 512 << 10;
/// Of requests that are sent at once.
const TURN_REQUESTS: usize = 64;
/// With more than this to take, the shell is given no more.
const MAX_QUEUED_AT_ONCE: usize = 1 << 20;
/// What one in a map takes besides its text.
const ENTRY: usize = 64;
const TOO_LONG: &str = "there is too much in it";

/// What others have of the thread.
pub struct Far {
    pub context: Arc<Mutex<Map<String, Value>>>,
    inbox: Arc<Mutex<Inbox>>,
    outgoing: Arc<Outgoing>,
    teller: Teller,
}

/// What the thread has yet to send.
#[derive(Default)]
struct Outgoing {
    state: Mutex<Requests>,
    /// Told when nothing is left.
    sent: Condvar,
}

#[derive(Default)]
struct Requests {
    /// With about what each takes in memory.
    list: VecDeque<(Request, usize)>,
    bytes: usize,
    /// Some of it waits in the channel, or for the shell to take more input.
    queued: bool,
    /// Nothing is sent any more: the connection is gone, or too much waited for it and the thread is to close it.
    over: bool,
}

impl Requests {
    fn is_sent(&self) -> bool {
        self.list.is_empty() && !self.queued
    }

    fn close(&mut self) {
        (self.over, self.queued, self.bytes) = (true, false, 0);
        self.list = VecDeque::new();
    }
}

#[derive(Default)]
struct Inbox {
    notices: Vec<Notice>,
    bytes: usize,
    wake: Option<Wake>,
    /// The thread reads nothing until something is taken.
    held: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Far {
    pub fn on_notice(&self, wake: Wake) {
        let mut inbox = lock(&self.inbox);
        inbox.wake = Some(wake.clone());
        let any = !inbox.notices.is_empty();
        drop(inbox);
        if any {
            wake();
        }
    }

    pub fn take(&self) -> Vec<Notice> {
        let mut inbox = lock(&self.inbox);
        inbox.bytes = 0;
        let held = std::mem::take(&mut inbox.held);
        let notices = std::mem::take(&mut inbox.notices);
        drop(inbox);
        if held {
            self.teller.tell();
        }
        notices
    }

    pub fn send(&self, request: Request) {
        let bytes = weight(&request);
        let mut state = lock(&self.outgoing.state);
        if state.over {
            return;
        }
        state.bytes += bytes;
        state.list.push_back((request, bytes));
        // One alone is for the channel to refuse.
        if state.bytes > MAX_QUEUED && state.list.len() > 1 {
            state.close();
        }
        drop(state);
        self.teller.tell();
    }

    /// Or the connection is gone.
    pub fn wait_until_sent(&self, longest: Duration) {
        let state = lock(&self.outgoing.state);
        drop(self.outgoing.sent.wait_timeout_while(state, longest, |state| !state.is_sent()));
    }
}

/// About what a request takes in memory.
fn weight(request: &Request) -> usize {
    let texts = |texts: &[String]| texts.iter().map(|text| size_of::<String>() + text.len()).sum::<usize>();
    let more = match request {
        Request::Call { name, arguments, .. } => name.len() + weight_of(arguments),
        Request::Message { name, data } => name.len() + weight_of(data),
        Request::Process { request, .. } => {
            let environment = request.environment.iter();
            let environment =
                environment.map(|(name, value)| ENTRY + name.len() + value.as_ref().map_or(0, String::len));
            texts(&request.command)
                + texts(&request.callers)
                + request.working_directory.len()
                + environment.sum::<usize>()
        }
        Request::ToProcess { order: ProcessOrder::Write(bytes), .. } => bytes.len(),
        Request::Targets(targets) => {
            let functions = targets.iter().flat_map(|target| &target.functions);
            functions.map(|function| ENTRY * (1 + function.arguments.len())).sum::<usize>() + ENTRY * targets.len()
        }
        Request::Failed(error) => error.len(),
        Request::ToProcess { .. } | Request::Stopped { .. } | Request::Ready => 0,
    };
    size_of::<(Request, usize)>() + more
}

fn weight_of(value: &Value) -> usize {
    let more = match value {
        Value::String(text) => text.len(),
        Value::Array(list) => list.iter().map(weight_of).sum(),
        Value::Object(object) => object.iter().map(|(name, value)| ENTRY + name.len() + weight_of(value)).sum(),
        _ => 0,
    };
    size_of::<Value>() + more
}

/// Who asked for a program.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asker {
    Qml,
    Script,
    /// It doesn't listen any more.
    Nobody,
}

/// What the plugin writes to its programs. However small the pieces are, the shell gets no more messages than it takes.
struct Inputs {
    window: Window,
    /// Those with some that has to wait, the next one first.
    waiting: VecDeque<Waiting>,
}

struct Waiting {
    call: u64,
    bytes: VecDeque<u8>,
    ends: bool,
}

struct Near {
    listener: Listener,
    channel: Option<Channel>,
    relay: Option<Relay>,
    proxy: Option<ProxyRelay>,
    inputs: Inputs,
    /// Programs whose end wasn't told yet.
    programs: HashMap<u64, Asker>,
    context: Arc<Mutex<Map<String, Value>>>,
    inbox: Arc<Mutex<Inbox>>,
    outgoing: Arc<Outgoing>,
}

/// `scripts` is whether those in the sandbox can start programs that the shell runs.
pub fn start(
    control: OwnedFd,
    context: Map<String, Value>,
    scripts: bool,
    proxy: Option<(TcpListener, OwnedFd)>,
) -> io::Result<Far> {
    let context = Arc::new(Mutex::new(context));
    let (inbox, outgoing) = (Arc::default(), Arc::default());
    let (tell, told) = mpsc::channel();
    let shared = (Arc::clone(&context), Arc::clone(&inbox), Arc::clone(&outgoing));
    let run = move || {
        let (context, inbox, outgoing) = shared;
        let made = Reactor::new().and_then(|reactor| {
            let scope = |part| reactor.scope(Owner { worker: 1, part });
            let near = Near {
                listener: scope(MAIN).listen(),
                channel: Some(Channel::new(&scope(CONTROL), control, None)?),
                relay: if scripts { Relay::new(scope(RELAY)).ok() } else { None },
                proxy: proxy.map(|(listener, ours)| ProxyRelay::new(scope(PROXY), listener, ours)).transpose()?,
                inputs: Inputs { window: Window::new(&scope(INPUT)), waiting: VecDeque::new() },
                programs: HashMap::new(),
                context,
                inbox,
                outgoing,
            };
            Ok((reactor, near))
        });
        match made {
            Ok((reactor, near)) => {
                let _ = tell.send(Ok(near.listener.teller()));
                near.run(reactor);
            }
            Err(error) => drop(tell.send(Err(error))),
        }
    };
    std::thread::Builder::new().name("shell".into()).stack_size(STACK).spawn(run)?;
    let teller = told.recv().unwrap_or_else(|_| Err(io::ErrorKind::Other.into()))?;
    Ok(Far { context, inbox, outgoing, teller })
}

fn message(value: Value) -> Message {
    match value {
        Value::Object(object) => Message::Json(object),
        _ => Message::Json(Map::new()),
    }
}

impl Near {
    fn run(mut self, mut reactor: Reactor) {
        while let Ok(happened) = reactor.wait() {
            match happened.owner.part {
                MAIN => {
                    self.listener.heard();
                    if let Some(channel) = &mut self.channel {
                        let _ = channel.hold(lock(&self.inbox).held);
                    }
                }
                CONTROL => self.channel_ready(happened.what),
                RELAY => self.with_relay(|relay, events| relay.happened(happened.key, happened.what, events)),
                INPUT => {
                    self.inputs.window.ended();
                    self.give_input();
                }
                _ => {
                    if let Some(proxy) = &mut self.proxy {
                        proxy.happened(happened.key, happened.what);
                    }
                }
            }
            self.requests();
        }
    }

    /// Sends some of what there is, unless the shell has yet to take what was sent before.
    fn requests(&mut self) {
        let waits = |channel: &Option<Channel>| channel.as_ref().map_or(0, Channel::queued);
        for _ in 0..TURN_REQUESTS {
            let mut state = lock(&self.outgoing.state);
            if state.over && self.channel.is_some() {
                drop(state);
                return self.lost(Closed::Broken("the shell doesn't take what is sent to it"));
            }
            let next = if waits(&self.channel) < MAX_QUEUED_AT_ONCE { state.list.pop_front() } else { None };
            let Some((request, bytes)) = next else { break };
            state.bytes -= bytes;
            // Before this one isn't in the list any more, or somebody would take it for sent.
            state.queued = true;
            drop(state);
            self.request(request);
        }
        let queued = waits(&self.channel);
        let mut state = lock(&self.outgoing.state);
        state.queued = queued > 0 || !self.inputs.waiting.is_empty();
        if state.is_sent() {
            self.outgoing.sent.notify_all();
        } else if queued < MAX_QUEUED_AT_ONCE && !state.list.is_empty() {
            self.listener.teller().tell();
        }
    }

    fn notify(&mut self, notice: Notice, bytes: usize) {
        let mut inbox = lock(&self.inbox);
        let first = inbox.notices.is_empty();
        inbox.notices.push(notice);
        inbox.bytes += bytes;
        inbox.held |= inbox.bytes > MAX_TO_TAKE;
        let (wake, held) = (inbox.wake.clone().filter(|_| first), inbox.held);
        drop(inbox);
        if held && let Some(channel) = &mut self.channel {
            let _ = channel.hold(true);
        }
        if let Some(wake) = wake {
            wake();
        }
    }

    fn channel_ready(&mut self, what: What) {
        let Some(channel) = &mut self.channel else { return };
        let flushed =
            if matches!(what, What::Ready { writable: true, .. }) { channel.flush().map(drop) } else { Ok(()) };
        match flushed.and_then(|()| channel.take()) {
            Ok(Some((message, bytes))) => self.told(message, bytes),
            Ok(None) => {}
            Err(closed) => self.lost(closed),
        }
    }

    fn lost(&mut self, closed: Closed) {
        if let Closed::Broken(reason) = closed {
            eprintln!("The connection to the shell broke: {reason}");
        }
        self.channel = None;
        self.relay = None;
        self.proxy = None;
        self.inputs.waiting.clear();
        lock(&self.outgoing.state).close();
        self.outgoing.sent.notify_all();
        self.notify(Notice::Closed, 0);
    }

    /// False for one that is too long.
    fn send(&mut self, message: &Message) -> bool {
        let Some(channel) = &mut self.channel else { return true };
        match channel.send(message) {
            Ok(sent) => sent,
            Err(closed) => {
                self.lost(closed);
                true
            }
        }
    }

    fn tell(&mut self, value: Value) {
        if !self.send(&message(value)) {
            eprintln!("A message to the shell is too long and isn't sent");
        }
    }

    fn request(&mut self, request: Request) {
        match request {
            Request::Call { call, name, arguments } => {
                if !self.send(&message(json!({ "t": "call", "id": call, "name": name, "args": arguments }))) {
                    self.notify(Notice::Reply { call, result: Err(TOO_LONG.into()) }, 0);
                }
            }
            Request::Message { name, data } => {
                self.tell(json!({ "t": "message", "name": name, "data": data }));
            }
            Request::Process { call, request } => self.ask(call, request, Asker::Qml),
            Request::ToProcess { call, order } => self.order(call, order),
            Request::Stopped { pid } => self.with_relay(|relay, events| relay.stopped(pid, events)),
            Request::Targets(targets) => {
                let targets: Vec<_> = targets.iter().map(target).collect();
                self.tell(json!({ "t": "ipc.targets", "targets": targets }));
            }
            Request::Ready => self.tell(json!({ "t": "ready" })),
            Request::Failed(error) => self.tell(json!({ "t": "error", "message": error })),
        }
    }

    fn ask(&mut self, call: u64, request: ProcessRequest, asker: Asker) {
        self.programs.insert(call, asker);
        let ProcessRequest { command, environment, clear_environment, working_directory, streams, callers, detached } =
            request;
        let arguments = json!({
            "command": command,
            "environment": environment,
            "clearEnvironment": clear_environment,
            "workingDirectory": working_directory,
            "stdin": streams.input,
            "stdout": streams.output,
            "stderr": streams.errors,
            "files": callers,
            "detached": detached,
        });
        if !self.send(&message(json!({ "t": "call", "id": call, "name": "process", "args": arguments }))) {
            self.report(call, ProcessReport::Finished(Err(TOO_LONG.into())), 0);
        }
    }

    fn order(&mut self, call: u64, order: ProcessOrder) {
        let Some(asker) = self.programs.get_mut(&call).filter(|asker| **asker != Asker::Nobody) else { return };
        let waiting = self.inputs.waiting.iter_mut().find(|waiting| waiting.call == call);
        match order {
            // What the scripts have for theirs was counted when it was read.
            ProcessOrder::Write(bytes) if *asker == Asker::Qml => {
                match waiting {
                    Some(waiting) => waiting.bytes.extend(bytes),
                    None => self.inputs.waiting.push_back(Waiting { call, bytes: bytes.into(), ends: false }),
                }
                self.give_input();
            }
            ProcessOrder::EndInput if let Some(waiting) = waiting => waiting.ends = true,
            ProcessOrder::Write(bytes) => {
                for piece in bytes.chunks(PIECE) {
                    self.send(&Message::Bytes { call, stream: Stream::Input, bytes: piece.to_vec() });
                }
            }
            ProcessOrder::EndInput => self.tell(json!({ "t": "proc.eof", "id": call })),
            ProcessOrder::Pause(paused) => {
                self.tell(json!({ "t": "proc.pause", "id": call, "paused": paused }));
            }
            ProcessOrder::Signal(signal) => {
                self.tell(json!({ "t": "proc.signal", "id": call, "signal": signal }));
            }
            ProcessOrder::Forget => {
                *asker = Asker::Nobody;
                self.inputs.waiting.retain(|waiting| waiting.call != call);
                self.tell(json!({ "t": "proc.forget", "id": call }));
            }
        }
    }

    /// A piece for each in turn, for as long as the shell takes more.
    fn give_input(&mut self) {
        while self.inputs.window.takes_input()
            && let Some(mut next) = self.inputs.waiting.pop_front()
        {
            let bytes: Vec<u8> = next.bytes.drain(..next.bytes.len().min(PIECE)).collect();
            self.inputs.window.count(bytes.len());
            self.send(&Message::Bytes { call: next.call, stream: Stream::Input, bytes });
            if !next.bytes.is_empty() {
                self.inputs.waiting.push_back(next);
            } else if next.ends {
                self.tell(json!({ "t": "proc.eof", "id": next.call }));
            }
        }
    }

    fn with_relay(&mut self, run: impl FnOnce(&mut Relay, &mut Vec<RelayEvent>)) {
        let Some(relay) = &mut self.relay else { return };
        let mut events = Vec::new();
        run(relay, &mut events);
        for event in events {
            match event {
                RelayEvent::Start { call, request } => self.ask(call, request, Asker::Script),
                RelayEvent::Order { call, order } => self.order(call, order),
            }
        }
    }

    fn report(&mut self, call: u64, report: ProcessReport, bytes: usize) {
        let asker = self.programs.get(&call).copied();
        if matches!(report, ProcessReport::Finished(_)) {
            self.programs.remove(&call);
            self.inputs.waiting.retain(|waiting| waiting.call != call);
        }
        match asker {
            Some(Asker::Qml) => self.notify(Notice::OfProcess { call, report }, bytes),
            Some(Asker::Script) => self.with_relay(|relay, events| {
                relay.report(call, &report, events);
            }),
            _ => {}
        }
    }

    /// What the shell said.
    fn told(&mut self, message: Message, size: usize) {
        let mut object = match message {
            Message::Json(object) => object,
            Message::Bytes { call, stream, bytes } => {
                return self.report(call, ProcessReport::Output { stream, bytes }, size);
            }
        };
        let id = object.get("id").and_then(Value::as_u64).unwrap_or(0);
        let mut take = |name: &str| object.remove(name).unwrap_or_default();
        let text = |value: Value| if let Value::String(text) = value { text } else { String::new() };
        match text(take("t")).as_str() {
            "context" => {
                let Value::Object(context) = take("data") else { return };
                lock(&self.context).clone_from(&context);
                self.notify(Notice::Context(context), size);
            }
            "message" => self.notify(Notice::Message { name: text(take("name")), data: take("data") }, size),
            "ipc.call" => {
                let Value::Array(arguments) = take("arguments") else { return };
                let arguments = arguments.into_iter().map(text).collect();
                let (target, function) = (text(take("target")), text(take("function")));
                self.notify(Notice::CallTarget { target, function, arguments }, size);
            }
            "proc.started" => {
                let pid = take("pid").as_u64().and_then(|pid| pid.try_into().ok()).unwrap_or(0);
                self.report(id, ProcessReport::Started { pid }, size);
            }
            "proc.input" => {
                let state = match (take("closed") == true, take("wanted") == true) {
                    (true, _) => InputState::Closed,
                    (_, true) => InputState::Wanted,
                    _ => InputState::Held,
                };
                self.report(id, ProcessReport::Input(state), size);
            }
            "reply" => {
                let error = match text(take("error")) {
                    error if error.is_empty() => "refused".to_owned(),
                    error => error,
                };
                let result = if take("ok") == true { Ok(take("result")) } else { Err(error) };
                if !self.programs.contains_key(&id) {
                    return self.notify(Notice::Reply { call: id, result }, size);
                }
                let result = result.map(|end| Finished {
                    exit_code: end["exitCode"].as_i64().and_then(|code| code.try_into().ok()).unwrap_or(0),
                    crashed: end["crashed"] == true,
                    timed_out: end["timedOut"] == true,
                });
                self.report(id, ProcessReport::Finished(result), size);
            }
            _ => {}
        }
    }
}

fn target(target: &RemoteTarget) -> Value {
    let function = |function: &crate::host::RemoteFunction| {
        let arguments = function.arguments.iter().map(|(name, kind)| format!("{name}: {kind}"));
        json!({ "name": function.name, "arguments": arguments.collect::<Vec<_>>() })
    };
    json!({ "name": target.name, "functions": target.functions.iter().map(function).collect::<Vec<_>>() })
}

#[cfg(test)]
mod tests {
    use rustix::net::{AddressFamily, RecvFlags, SocketFlags, SocketType, socketpair};

    use super::*;
    use crate::channel::Rate;

    #[test]
    fn many_small_writes_to_a_program_are_few_messages() {
        let (near, shell) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
        let far = start(near, Map::new(), false, None).unwrap();
        far.send(Request::Process { call: 1, request: ProcessRequest::default() });
        let mut expected: Vec<u8> = Vec::new();
        for number in 0..5000 {
            let line = format!("{number}\n").into_bytes();
            expected.extend(&line);
            far.send(Request::ToProcess { call: 1, order: ProcessOrder::Write(line) });
        }
        far.send(Request::ToProcess { call: 1, order: ProcessOrder::EndInput });
        // As before a worker ends: then all of it is on its way.
        far.wait_until_sent(Duration::from_secs(10));
        let mut sent = vec![0; 1 << 20];
        let (_, count) = rustix::net::recv(&shell, &mut sent[..], RecvFlags::PEEK).unwrap();
        assert!(sent[..count].windows(8).any(|text| text == b"proc.eof"), "{count}");

        let mut reactor = Reactor::new().unwrap();
        let rate = Rate { bytes: 1 << 20, messages: 1000, values: 1000 };
        let mut channel = Channel::new(&reactor.scope(Owner { worker: 1, part: 0 }), shell, Some(rate)).unwrap();
        let mut got = Vec::new();
        loop {
            reactor.wait().unwrap();
            match channel.take().unwrap() {
                Some((Message::Bytes { bytes, .. }, _)) => got.extend(bytes),
                Some((Message::Json(object), _)) if object["t"] == "proc.eof" => break,
                _ => {}
            }
        }
        assert!(got == expected);
    }
}
