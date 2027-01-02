// Ported from dux-qt-runtime (LGPL-3.0-only).
//! In a worker: the shell that it asks. Programs that the shell runs for it are [`Asked`].
use super::types::host as own;
use super::*;
use crate::child::Event;
use crate::process;
use dux_sandbox::channel::Stream;
use dux_sandbox::host::{RemoteFunction, RemoteTarget, Wake};
use dux_sandbox::process::{Finished, INPUT_STEP, InputState, Streams};
use dux_sandbox::worker::{
    Connection, Notice, ProcessOrder, ProcessReport, ProcessRequest, Request, connection, next_call,
};
use dux_services::ipc::{WireFunction, WireTarget};
use serde_json::{Map, Value as Json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::Duration;

/// The connection to the shell. Tests have one without a shell.
pub(crate) trait Line {
    fn context(&self) -> Map<String, Json>;
    fn on_notice(&self, wake: Wake);
    fn take(&self) -> Vec<Notice>;
    fn send(&self, request: Request);
    /// The shell is asked for some programs at least.
    fn relays_any(&self) -> bool;
    fn relays(&self, command: &[String]) -> bool;
}
impl Line for &'static Connection {
    fn context(&self) -> Map<String, Json> {
        Connection::context(self)
    }
    fn on_notice(&self, wake: Wake) {
        Connection::on_notice(self, wake)
    }
    fn take(&self) -> Vec<Notice> {
        Connection::take(self)
    }
    fn send(&self, request: Request) {
        Connection::send(self, request)
    }
    fn relays_any(&self) -> bool {
        self.config().host_processes
    }
    fn relays(&self, command: &[String]) -> bool {
        Connection::relays(self, command)
    }
}

/// What the engine has of the shell. Provided before the first turn in tests.
pub(crate) struct Link(pub Option<Rc<Shell>>);
impl Default for Link {
    fn default() -> Self {
        Self(connection().map(|c| Rc::new(Shell::new(Box::new(c)))))
    }
}
pub(crate) struct Shell {
    line: Box<dyn Line>,
    /// As of the last notice that was handled. The connection may have a later one.
    context: RefCell<Map<String, Json>>,
    /// What waits for an answer of it: a function or a `Process`.
    calls: RefCell<HashMap<u64, Waiting>>,
    host: RefCell<WeakObj>,
    /// A later turn tells it of the IPC targets.
    targets_wait: Cell<bool>,
    has_told_targets: Cell<bool>,
}
#[derive(Clone)]
enum Waiting {
    Function(Value),
    Process(WeakObj),
}
impl Shell {
    pub fn new(line: Box<dyn Line>) -> Self {
        let context = RefCell::new(line.context());
        Self {
            line,
            context,
            calls: RefCell::default(),
            host: RefCell::default(),
            targets_wait: Cell::default(),
            has_told_targets: Cell::default(),
        }
    }
}
fn shell(e: &Engine) -> Option<Rc<Shell>> {
    e.provided_or(Link::default).0.clone()
}

pub(super) fn register(e: &Engine) {
    if !cfg!(test) && connection().is_none() {
        return;
    }
    // Once the engine is in an event loop, which is what wakes it.
    e.after_with_engine(Duration::ZERO, |e| {
        if let Some(shell) = shell(e) {
            e.on_poll(listen);
            shell.line.on_notice(e.waker());
            // The configuration before this one can have had some.
            if !shell.has_told_targets.get() {
                targets_changed(e)
            }
        }
    });
}
fn listen(e: &Engine) {
    let Some(shell) = shell(e) else { return };
    for notice in shell.line.take() {
        let (shell, weak) = (shell.clone(), e.downgrade());
        e.later(move || {
            if let Some(e) = weak.upgrade() {
                shell.noticed(&e, notice)
            }
        });
    }
}

impl Shell {
    fn noticed(&self, e: &Engine, notice: Notice) {
        let host = there(&self.host.borrow());
        match notice {
            Notice::Context(context) => {
                self.context.replace(context);
                if let Some(host) = host {
                    host.announce(own::CONTEXT)
                }
            }
            Notice::Message { name, data } => {
                if let Some(host) = host {
                    host.emit(own::MESSAGE, &[name.into(), json::decode_sent(&host, &data)])
                }
            }
            Notice::Reply { call, result } => {
                let Some(Waiting::Function(f)) = self.calls.borrow_mut().remove(&call) else { return };
                let Some(host) = host else { return };
                let answer = match result {
                    Ok(result) => [json::decode_sent(&host, &result), Value::Undefined],
                    Err(why) if why.is_empty() => [Value::Undefined, "failed".into()],
                    Err(why) => [Value::Undefined, why.into()],
                };
                if let Err(error) = e.call(&f, &Value::Undefined, &answer) {
                    let text = format!("Error in a SandboxHost.call callback: {error}");
                    log(e, &HOST, Level::Warning, &text)
                }
            }
            Notice::OfProcess { call, report } => self.reported(call, report),
            Notice::CallTarget { target, function, arguments } => {
                if !ipc::call_with_text(e, &target, &function, &arguments) {
                    let text = format!("IPC call did not fit {target}.{function}");
                    log(e, &HOST, Level::Warning, &text)
                }
            }
            Notice::Closed => {
                log(e, &HOST, Level::Info, "The shell closed the connection, exiting.");
                e.quit(0)
            }
        }
    }

    fn reported(&self, call: u64, report: ProcessReport) {
        let Some(Waiting::Process(o)) = self.calls.borrow().get(&call).cloned() else { return };
        let Some(o) = there(&o) else { return };
        let Some(asked) = process::asked(&o).filter(|p| p.asked().is_some_and(|a| a.call == call)) else { return };
        let Some(asked) = asked.asked() else { return };
        match report {
            ProcessReport::Started { pid } => {
                asked.pid.set(pid as i32);
                process::happened(&o, Event::Started)
            }
            ProcessReport::Output { stream, bytes } => {
                let is_full = {
                    let stream = &mut asked.unread.borrow_mut()[usize::from(stream == Stream::Errors)];
                    stream.extend_from_slice(&bytes);
                    stream.len() >= MOST_UNREAD
                };
                if is_full && !asked.is_paused.replace(true) {
                    asked.order(ProcessOrder::Pause(true))
                }
                process::happened(&o, Event::Output)
            }
            ProcessReport::Input(InputState::Closed) => {
                asked.input.replace(Input { is_closed: true, ..Input::default() });
            }
            ProcessReport::Input(state) => {
                asked.input.borrow_mut().is_held = state == InputState::Held;
                asked.input.borrow_mut().given = 0;
                asked.feed()
            }
            ProcessReport::Finished(end) => {
                self.calls.borrow_mut().remove(&call);
                asked.is_done.set(true);
                match end {
                    Ok(Finished { exit_code, crashed, timed_out }) => {
                        process::ended(&o, exit_code, crashed || timed_out)
                    }
                    Err(why) => process::refused(&o, if why.is_empty() { "refused" } else { &why }),
                }
            }
        }
    }
}

/// Once this much waits for the parsers, the program waits as well.
const MOST_UNREAD: usize = 1 << 20;

/// A program that the shell runs for a `Process`, or may yet refuse. Dropping it ends it.
pub(crate) struct Asked {
    shell: Rc<Shell>,
    call: u64,
    pid: Cell<i32>,
    unread: RefCell<[Vec<u8>; 2]>,
    is_paused: Cell<bool>,
    is_done: Cell<bool>,
    input: RefCell<Input>,
}
/// What the program is yet to get. The shell ends one that has too much waiting there.
#[derive(Default)]
struct Input {
    waiting: VecDeque<u8>,
    /// Since the shell last said whether it wants more.
    given: usize,
    is_held: bool,
    /// Once the rest is sent.
    ends: bool,
    /// Nothing more is taken, from either side.
    is_closed: bool,
}
impl Asked {
    fn order(&self, order: ProcessOrder) {
        if !self.is_done.get() {
            self.shell.line.send(Request::ToProcess { call: self.call, order })
        }
    }
    /// `None` until it runs.
    pub fn id(&self) -> Option<i32> {
        Some(self.pid.get()).filter(|id| *id != 0)
    }
    pub fn signal(&self, number: i32) {
        self.order(ProcessOrder::Signal(number))
    }
    pub fn write(&self, bytes: &[u8]) {
        if !self.input.borrow().is_closed {
            self.input.borrow_mut().waiting.extend(bytes);
            self.feed()
        }
    }
    pub fn end_input(&self) {
        if !std::mem::replace(&mut self.input.borrow_mut().is_closed, true) {
            self.input.borrow_mut().ends = true;
            self.feed()
        }
    }
    fn feed(&self) {
        let mut input = self.input.borrow_mut();
        let more = if input.is_held { 0 } else { INPUT_STEP.saturating_sub(input.given).min(input.waiting.len()) };
        if more > 0 {
            input.given += more;
            self.order(ProcessOrder::Write(input.waiting.drain(..more).collect()))
        }
        if input.waiting.is_empty() {
            input.waiting.shrink_to(INPUT_STEP);
            if std::mem::take(&mut input.ends) {
                self.order(ProcessOrder::EndInput)
            }
        }
    }
    pub fn take(&self) -> [Vec<u8>; 2] {
        let taken = self.unread.take();
        if self.is_paused.take() {
            self.order(ProcessOrder::Pause(false))
        }
        taken
    }
}
impl Drop for Asked {
    fn drop(&mut self) {
        self.order(ProcessOrder::Forget);
        self.shell.calls.borrow_mut().remove(&self.call);
    }
}

/// What is to run, with the values QML gave.
pub(crate) struct Wanted<'a> {
    pub command: Vec<String>,
    pub dir: &'a str,
    pub clear: bool,
    pub environment: Value,
}
impl Wanted<'_> {
    fn request(self, e: &Engine, owner: Option<&Obj>) -> ProcessRequest {
        let changes = match &self.environment {
            Value::Js(r) => e.js().entries(r),
            _ => Vec::new(),
        };
        let change = |(name, value): (Rc<str>, Value)| match value {
            Value::Undefined => None,
            value => Some((name.to_string(), (!value.is_nullish()).then(|| value.text().to_string()))),
        };
        ProcessRequest {
            command: self.command,
            environment: changes.into_iter().filter_map(change).collect::<BTreeMap<_, _>>(),
            clear_environment: self.clear,
            working_directory: self.dir.to_owned(),
            callers: callers(e, owner),
            ..ProcessRequest::default()
        }
    }
}

/// Whether the shell runs this command, and not the sandbox.
pub(crate) fn relays(e: &Engine, command: &[String]) -> bool {
    shell(e).is_some_and(|shell| shell.line.relays(command))
}
/// Asks the shell to run it for a `Process`, which hears what becomes of it. Input, output and errors are what it wants
/// to have a part in.
pub(crate) fn start(o: &Obj, wanted: Wanted, [input, output, errors]: [bool; 3]) -> Option<Asked> {
    let shell = shell(o.engine())?;
    let call = next_call();
    let request = ProcessRequest { streams: Streams { input, output, errors }, ..wanted.request(o.engine(), Some(o)) };
    shell.calls.borrow_mut().insert(call, Waiting::Process(o.downgrade()));
    shell.line.send(Request::Process { call, request });
    Some(Asked {
        shell,
        call,
        pid: Cell::default(),
        unread: RefCell::default(),
        is_paused: Cell::default(),
        is_done: Cell::default(),
        input: RefCell::default(),
    })
}
pub(crate) fn start_detached(e: &Engine, wanted: Wanted) {
    if let Some(shell) = shell(e) {
        let request = ProcessRequest { detached: true, ..wanted.request(e, None) };
        shell.line.send(Request::Process { call: next_call(), request })
    }
}
/// A process the worker started itself got a signal that it doesn't see. What it stands in for is to get it too.
pub(crate) fn stopped(e: &Engine, pid: i32) {
    if let (Some(shell), Ok(pid)) = (shell(e), pid.try_into()) {
        shell.line.send(Request::Stopped { pid })
    }
}

/// What tells the programs inside of the sandbox whose they are, for those that the shell is asked for.
pub(crate) fn mark(e: &Engine, owner: Option<&Obj>, cmd: &mut std::process::Command) {
    if shell(e).is_some_and(|shell| shell.line.relays_any()) {
        let callers = callers(e, owner);
        if !callers.is_empty() {
            cmd.env(CALLERS, callers.join("\n"));
        }
    }
}
const CALLERS: &str = "DUX_SANDBOX_CALLERS";
const MOST_CALLERS: usize = 16;

/// The files of the QML code that a command comes from, the nearest first. Several plugins can share a worker, and the
/// shell names the one that asks. It is the worker's word and no more.
///
/// Code that starts processes for others can say whose one is, in a property `callers` of its `Process` that lists their
/// files.
fn callers(e: &Engine, owner: Option<&Obj>) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut add = |file: &str| {
        if !file.is_empty() && files.len() < MOST_CALLERS && !files.iter().any(|f| f == file) {
            files.push(file.to_owned())
        }
    };
    if let Some(o) = owner
        && let Some(named) = o.get_named("callers")
    {
        values(o, &named).iter().for_each(|file| add(&file.text()));
    }
    for place in e.script_places().iter().take(MOST_CALLERS) {
        let is_line = |line: &str| line.bytes().all(|b| b.is_ascii_digit());
        add(place.rsplit_once(':').filter(|(_, line)| is_line(line)).map_or(place, |(file, _)| file));
    }
    // One that starts by itself has no code running, only the file it is written in.
    let mut next = owner.cloned();
    while let Some(o) = next {
        if let Some(ctx) = o.ctx() {
            add(ctx.doc().url());
        }
        next = o.parent();
    }
    files
}

/// The IPC handlers of this process are others now. The shell, if it lets them, answers for them: a worker has no server.
pub(crate) fn targets_changed(e: &Engine) {
    let Some(shell) = shell(e).filter(|shell| !shell.targets_wait.replace(true)) else { return };
    shell.has_told_targets.set(true);
    let weak = e.downgrade();
    e.later(move || {
        shell.targets_wait.set(false);
        if let Some(e) = weak.upgrade() {
            let function = |f: WireFunction| RemoteFunction { name: f.name, arguments: f.arguments };
            let target = |t: WireTarget| RemoteTarget {
                name: t.name,
                functions: t.functions.into_iter().map(function).collect(),
            };
            shell.line.send(Request::Targets(ipc::own_targets(&e).into_iter().map(target).collect()))
        }
    });
}

#[derive(Default)]
pub struct Host;
impl Native for Host {
    fn begin(&self, o: &Obj) {
        if let Some(shell) = shell(o.engine()) {
            shell.host.replace(o.downgrade());
            o.set_quiet(own::CONNECTED, true);
        }
    }
    fn read(&self, o: &Obj, _: Slot) -> Value {
        let context = shell(o.engine()).map(|shell| shell.context.borrow().clone()).unwrap_or_default();
        json::decode_sent(o, &Json::Object(context))
    }
}
pub(super) fn call(o: &Obj, name: &str, arguments: Value, callback: &Value) {
    let e = o.engine();
    let callback = Some(callback.clone()).filter(|f| matches!(f, Value::Js(_)) && e.js().is_function(f));
    let Some(shell) = shell(e) else {
        if let Some(f) = callback {
            e.run(&f, &Value::Undefined, &[Value::Undefined, "not in a sandbox".into()])
        }
        return;
    };
    let call = next_call();
    if let Some(f) = callback {
        shell.calls.borrow_mut().insert(call, Waiting::Function(f));
    }
    let arguments = json::encode_set(o, arguments);
    shell.line.send(Request::Call { call, name: name.into(), arguments })
}
pub(super) fn tell(o: &Obj, name: &str, data: Value) {
    if let Some(shell) = shell(o.engine()) {
        shell.line.send(Request::Message { name: name.into(), data: json::encode_set(o, data) })
    }
}
