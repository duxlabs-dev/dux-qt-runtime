// Ported from dux-qt-runtime (LGPL-3.0-only).
//! What the types do where there are workers: `Sandbox` and the calls of its worker. `elsewhere` has the same names.
use super::session::{Program, Session, Starter};
use super::types::{request, sandbox as own};
use super::*;
use dux_sandbox::host::{Event, MAX_PROCESSES, Order, RemoteFunction, RemoteTarget, Start, Wake};
use dux_sandbox::launch::{self, LaunchRequest, Mount};
use dux_sandbox::window::Gpu;
use dux_scene::AppEvent;
use dux_services::ipc::{WireFunction, WireTarget};
use serde_json::{Map, Value as Json};
use std::path::PathBuf;
use std::rc::Weak;
use std::sync::Arc;

pub use super::surface::Item;
pub(super) use super::worker::{Host, call, tell};

pub(super) fn register(e: &Engine) {
    layers::register(e);
    worker::register(e);
}

#[derive(Default)]
pub struct Sandbox {
    /// It is to run as soon as it can.
    wanted: Cell<bool>,
    is_complete: Cell<bool>,
    context: RefCell<Map<String, Json>>,
    pid: Cell<u32>,
    session: RefCell<Option<Rc<Session>>>,
    /// How often it was started or stopped, or was to be.
    turn: Cell<u64>,
    /// What was last told of the properties that starting and stopping change.
    told: RefCell<Vec<(Slot, Value)>>,
    /// The items that look for its windows.
    viewers: RefCell<Vec<WeakObj>>,
    hears: Cell<bool>,
}

fn state(o: &Obj) -> Option<&Sandbox> {
    o.state::<Sandbox>()
}
pub(super) fn session(o: &Obj) -> Option<Rc<Session>> {
    state(o)?.session.borrow().clone()
}
pub(super) fn viewers(o: &Obj) -> Vec<Obj> {
    state(o).map(|s| s.viewers.borrow().iter().filter_map(there).collect()).unwrap_or_default()
}
pub(super) fn add_viewer(o: &Obj, item: &Obj) {
    if let Some(s) = state(o) {
        s.viewers.borrow_mut().push(item.downgrade())
    }
}
pub(super) fn forget_viewer(o: &Obj, item: &Obj) {
    if let Some(s) = state(o) {
        s.viewers.borrow_mut().retain(|v| !v.is(item))
    }
}

fn strings(o: &Obj, slot: Slot) -> Vec<String> {
    values(o, &o.get(slot)).iter().map(|v| v.text().to_string()).collect()
}

impl Native for Sandbox {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            own::CONTEXT => json::decode(o, &Json::Object(self.context.borrow().clone())),
            own::RUNNING => self.session.borrow().is_some().into(),
            own::PID => self.pid.get().into(),
            own::AVAILABLE => launch::unavailable().is_none().into(),
            own::REASON => launch::unavailable().unwrap_or_default().into(),
            own::ENFORCED => launch::limits_enforced().into(),
            _ => Value::Undefined,
        }
    }
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            own::RUNNING => {
                self.wanted.set(value.truthy());
                match value.truthy() {
                    _ if !self.is_complete.get() => {}
                    true => start(o),
                    false => stop(o, ""),
                }
                None
            }
            own::CONTEXT => {
                set_context(o, self, value);
                None
            }
            // A binding that gives the same list anew changes nothing.
            own::READ | own::WRITE | own::DEVICES | own::HOSTS | own::PROGRAMS | own::RESERVED | own::MOUNTS => {
                let json = |v: Value| json::encode(o, v, 0);
                (json(value.clone()) != json(o.get(slot))).then_some(value)
            }
            _ => Some(value),
        }
    }
    fn complete(&self, o: &Obj) {
        self.is_complete.set(true);
        if self.wanted.get() {
            start(o)
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        let Some(s) = session(o) else { return };
        match slot {
            own::HIDDEN => s.set_hidden(o.flag(slot)),
            own::TARGETS | own::RESERVED => {
                s.policy.set(s.policy.get() + 1);
                let (policy, allowed) = (s.policy.get(), o.flag(own::TARGETS));
                let reserved = strings(o, own::RESERVED);
                ipc::keep_remote(o, |name| allowed && !reserved.iter().any(|r| r == name));
                s.order(Order::Targets { policy, allowed, reserved });
            }
            _ => {}
        }
    }
    fn leaving(&self, o: &Obj) {
        if let Some(s) = self.session.take() {
            s.end(o);
            ipc::remove_remote(o);
        }
        viewers(o).iter().for_each(surface::rebind);
    }
}

fn set_context(o: &Obj, sandbox: &Sandbox, value: Value) {
    let Json::Object(new) = json::encode(o, value, 0) else {
        return o.warn("The context of a Sandbox has to be an object.");
    };
    if *sandbox.context.borrow() == new {
        return;
    }
    sandbox.context.replace(new);
    // A worker that starts after this has it from its start.
    let before = session(o);
    o.announce(own::CONTEXT);
    let is_same = |s: &Rc<Session>| before.as_ref().is_some_and(|before| Rc::ptr_eq(before, s));
    // Several changes of one turn are one.
    let Some(s) = session(o).filter(|s| is_same(s) && !o.is_ending() && !s.context_waits.replace(true)) else { return };
    let s = Rc::downgrade(&s);
    o.engine().later(move || {
        let Some(s) = s.upgrade() else { return };
        s.context_waits.set(false);
        if let Some(context) = s.owner().as_ref().and_then(state).map(|sandbox| sandbox.context.borrow().clone()) {
            s.order(Order::Context(Json::Object(context)))
        }
    });
}

fn launch_request(o: &Obj, may_have_layers: bool) -> LaunchRequest {
    let paths = |slot| strings(o, slot).into_iter().map(PathBuf::from).collect();
    let mount = |v: &Value| {
        let mount = spawn::members(o, v);
        let path = |name| PathBuf::from(&*spawn::member(&mount, name).as_str().cloned().unwrap_or_default());
        Mount { source: path("source"), target: path("target") }
    };
    let home = o.string(own::HOME);
    LaunchRequest {
        entry: PathBuf::from(&*o.string(own::ENTRY)),
        read_paths: paths(own::READ),
        write_paths: paths(own::WRITE),
        device_paths: paths(own::DEVICES),
        mounts: values(o, &o.get(own::MOUNTS)).iter().map(mount).collect(),
        network: o.flag(own::NETWORK),
        network_hosts: strings(o, own::HOSTS),
        software_renderer: o.flag(own::SOFTWARE),
        home: (!home.is_empty()).then(|| PathBuf::from(&*home)),
        memory_limit: o.num(own::MEMORY).max(0.) as u32,
        host_processes: o.flag(own::PROCESSES),
        host_programs: strings(o, own::PROGRAMS),
        layer_surfaces: may_have_layers,
        offscreen: false,
    }
}

fn start(o: &Obj) {
    let Some(sandbox) = state(o) else { return };
    if sandbox.session.borrow().is_some() {
        return;
    }
    let turn = next_turn(sandbox);
    let e = o.engine();
    let platform = config(o).platform.clone();
    let may_have_layers = o.flag(own::LAYERS) && platform.as_ref().is_none_or(|p| p.plugin_name() != "xcb");
    if o.flag(own::LAYERS) && !may_have_layers {
        o.warn("layerSurfaces needs a Wayland session. The worker gets no windows.");
    }
    let gpu = (o.flag(own::GPU) && !o.flag(own::SOFTWARE)).then(|| platform.as_ref()?.client_buffers()?.gpu());
    let gpu = gpu.flatten().filter(|gpu| !launch::prefers_cpu(&gpu.node));
    let keyboard = input::keyboard(e);
    let start = Start {
        request: launch_request(o, may_have_layers),
        context: Json::Object(sandbox.context.borrow().clone()),
        gpu: gpu.map(|gpu| Gpu { node: gpu.node, device: gpu.device, formats: gpu.formats }),
        screens: if may_have_layers { session::screens(o) } else { Vec::new() },
        keyboard: keyboard.clone(),
        scale: platform.as_ref().map_or(1., |p| p.window_scale(None)),
        windows_hidden: o.flag(own::HIDDEN),
        ipc_targets: o.flag(own::TARGETS),
        reserved_targets: strings(o, own::RESERVED),
    };
    // Reading the lists can have run anything.
    if sandbox.turn.get() != turn || o.is_ending() {
        return;
    }
    let has_gpu = start.gpu.is_some();
    let id = e.next_id();
    let to = events::target(o);
    let wake: Wake = Arc::new(move || to.post(move |o| take(o, id)));
    let hub = match (e.provided_or(Starter::default).0)(start, wake) {
        Ok(hub) => hub,
        Err(why) => {
            o.warn(&format!("Could not start the sandboxed worker: {why}"));
            sandbox.wanted.set(false);
            o.set_quiet(own::ERROR, why);
            tell_new(o, sandbox, own::ERROR);
            // Whoever asked for it hears that it came to nothing.
            if sandbox.turn.get() == turn && !o.is_ending() {
                o.announce(own::RUNNING)
            }
            return;
        }
    };
    let s = Session::new(o, id, hub, may_have_layers, o.obj(own::MARK));
    s.input.starts_with(keyboard);
    sandbox.session.replace(Some(s));
    hear(o, sandbox);
    o.set_quiet(own::GPU_ACTIVE, has_gpu);
    o.set_quiet(own::ERROR, "");
    tell_new(o, sandbox, own::GPU_ACTIVE);
    tell_new(o, sandbox, own::ERROR);
    tell_session(o, sandbox, turn);
}

/// Each of these may start or stop a worker, which then tells of the same: all is as it is to be before the first, nothing
/// is set after, and each hears of a value once.
fn tell_new(o: &Obj, sandbox: &Sandbox, slot: Slot) {
    let now = o.get(slot);
    let mut told = sandbox.told.borrow_mut();
    let before = match told.iter_mut().find(|(s, _)| *s == slot) {
        Some((_, value)) => std::mem::replace(value, now.clone()),
        None => {
            told.push((slot, now.clone()));
            match slot {
                own::ERROR => "".into(),
                own::PID | own::TRACKED => 0.into(),
                _ => false.into(),
            }
        }
    };
    drop(told);
    if !before.same(&now) && !o.is_ending() {
        o.announce(slot)
    }
}

/// Follows what the workers hear of the screens and the keyboard.
fn hear(o: &Obj, sandbox: &Sandbox) {
    let Some(host) = o.engine().provided::<dux_quick::host::Host>().filter(|_| !sandbox.hears.replace(true)) else {
        return;
    };
    host.on_event_of(o, |o, event| {
        let Some(s) = session(o) else { return };
        match event {
            AppEvent::ScreensChanged if s.may_have_layers => {
                s.order(Order::Screens(session::screens(o)));
                layers::refresh(&s);
            }
            AppEvent::KeyboardChanged => s.keyboard_changed(o.engine()),
            _ => {}
        }
    });
}

/// The worker is another one from here on, or gone.
fn next_turn(sandbox: &Sandbox) -> u64 {
    sandbox.turn.set(sandbox.turn.get() + 1);
    sandbox.turn.get()
}
/// Tells of it, until someone who hears of it starts or stops a worker. That has told of the new one.
fn tell_session(o: &Obj, sandbox: &Sandbox, turn: u64) {
    let is_last = || sandbox.turn.get() == turn && !o.is_ending();
    for viewer in viewers(o) {
        if is_last() {
            surface::rebind(&viewer)
        }
    }
    if is_last() {
        o.emit(own::SESSION, &[])
    }
    tell_new(o, sandbox, own::RUNNING);
}

/// `error` is empty for a worker that is stopped or has ended well.
fn stop(o: &Obj, error: &str) {
    let Some(sandbox) = state(o) else { return };
    let turn = next_turn(sandbox);
    let Some(s) = sandbox.session.take() else { return };
    sandbox.wanted.set(false);
    ipc::remove_remote(o);
    sandbox.pid.set(0);
    o.set_quiet(own::TRACKED, 0);
    o.set_quiet(own::READY, false);
    o.set_quiet(own::GPU_ACTIVE, false);
    if !error.is_empty() {
        o.set_quiet(own::ERROR, error);
    }
    let requests: Vec<_> = s.requests.take().iter().filter_map(|(_, request)| there(request)).collect();
    requests.iter().for_each(|request| request.set_quiet(request::PENDING, false));

    // From here on something may start it again.
    s.end(o);
    for request in requests.iter().filter(|request| !request.is_ending()) {
        request.announce(request::PENDING);
        request.destroy_later();
    }
    if !error.is_empty() && !o.is_ending() {
        o.warn(&format!("Sandboxed worker stopped: {error}"));
    }
    for slot in [own::PID, own::TRACKED, own::READY, own::GPU_ACTIVE, own::ERROR] {
        tell_new(o, sandbox, slot);
    }
    tell_session(o, sandbox, turn);
}

/// Takes what the worker did. It is the one with this number, or nothing of it counts any more.
fn take(o: &Obj, id: u64) {
    let Some(s) = session(o).filter(|s| s.id == id && !o.is_ending()) else { return };
    for event in s.take().events {
        if s.has_ended() || o.is_ending() {
            return;
        }
        happened(o, &s, event);
    }
}

/// What the worker's output is logged under: the object's name if it has one.
fn label(o: &Obj) -> String {
    let name = o.get_named("objectName").map(|n| n.text()).filter(|n| !n.is_empty());
    name.map_or_else(|| o.string(own::ENTRY).rsplit('/').next().unwrap_or_default().to_owned(), |n| n.to_string())
}

fn happened(o: &Obj, s: &Rc<Session>, event: Event) {
    match event {
        Event::Started { pid } => {
            if let Some(sandbox) = state(o) {
                sandbox.pid.set(pid);
                tell_new(o, sandbox, own::PID);
            }
        }
        Event::Confined { landlock } => {
            let text = format!("Worker confined itself, landlock ABI {landlock}");
            log(o.engine(), SHELL, Level::Debug, &text)
        }
        Event::Ready => {
            o.set_quiet(own::READY, true);
            if let Some(sandbox) = state(o) {
                tell_new(o, sandbox, own::READY)
            }
        }
        Event::Log(line) => log(o.engine(), WORKER, Level::Info, &format!("{}: {line}", label(o))),
        Event::Call { call, name, arguments } => called(o, s, call, &name, &arguments),
        Event::Answered { call, error } => answered(o, s, call, error.is_some()),
        Event::Message { name, data } => o.emit(own::MESSAGE, &[name.into(), json::decode(o, &data)]),
        Event::TrackedEnded { call } => end_program(o, s, call),
        // By older rules. One by those of now is on its way.
        Event::Targets { policy, .. } if policy != s.policy.get() => {}
        Event::Targets { targets, .. } => {
            if o.flag(own::TARGETS) {
                let reserved = strings(o, own::RESERVED);
                let session = Rc::downgrade(s);
                let ask = move |target: &str, function: &str, arguments: Vec<String>| {
                    let (target, function) = (target.to_owned(), function.to_owned());
                    if let Some(s) = session.upgrade() {
                        s.order(Order::CallTarget { target, function, arguments })
                    }
                };
                let function = |f: RemoteFunction| WireFunction {
                    name: f.name,
                    return_type: "void".into(),
                    arguments: f.arguments,
                };
                let target = |t: RemoteTarget| WireTarget {
                    name: t.name,
                    functions: t.functions.into_iter().map(function).collect(),
                    ..WireTarget::default()
                };
                let allowed = targets.into_iter().filter(|t| !reserved.contains(&t.name));
                ipc::set_remote(o, allowed.map(target).collect(), Rc::new(ask));
            }
        }
        Event::Copied(text) => o.emit(own::COPIED, &[text.into()]),
        Event::Window(event) => s.happened(o, event),
        Event::Ended { code, error } => {
            stop(o, &error);
            if !o.is_ending() {
                o.emit(own::EXITED, &[code.into()])
            }
        }
    }
}

pub(super) fn send(o: &Obj, name: &str, data: Value) {
    if let Some(s) = session(o) {
        s.order(Order::Send { name: name.into(), data: json::encode(o, data, 0) })
    }
}

/// A call of the worker.
#[derive(Default)]
pub struct Request {
    session: RefCell<Weak<Session>>,
    call: Cell<u64>,
    is_held: Cell<bool>,
    /// A program was started for it. The worker is answered by what becomes of that.
    runs: Cell<Runs>,
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Runs {
    #[default]
    No,
    Attached,
    Detached,
}
impl Native for Request {}

fn called(o: &Obj, s: &Rc<Session>, call: u64, name: &str, arguments: &Json) {
    let r = services::child(o, &types::REQUEST);
    r.set_quiet(request::NAME, name);
    r.set_quiet(request::ARGS, json::decode(o, arguments));
    if let Some(state) = r.state::<Request>() {
        state.session.replace(Rc::downgrade(s));
        state.call.set(call);
    }
    s.requests.borrow_mut().push((call, r.downgrade()));
    o.emit(own::REQUESTED, &[r.clone().into()]);
    if r.state::<Request>().is_some_and(|r| !r.is_held.get()) {
        fail(&r, "not handled")
    }
}

/// The session that a request still waits in.
fn waits_in(r: &Obj) -> Option<(Rc<Session>, &Request)> {
    let state = r.state::<Request>().filter(|_| !r.is_ending() && r.flag(request::PENDING))?;
    let session = state.session.borrow().upgrade().filter(|s| !s.has_ended())?;
    Some((session, state))
}
fn finish(r: &Obj, result: Result<Json, String>) {
    // One that runs without ties has its answer as soon as it has started.
    let Some((s, state)) = waits_in(r).filter(|(_, state)| state.runs.get() != Runs::Detached) else { return };
    let call = state.call.get();
    s.requests.borrow_mut().retain(|(c, _)| *c != call);
    s.programs.borrow_mut().retain(|p| p.call != call);
    s.order(Order::Answer { call, result });
    r.set(request::PENDING, false);
    r.destroy_later();
}
pub(super) fn reply(r: &Obj, result: Value) {
    finish(r, Ok(json::encode(r, result, 0)))
}
pub(super) fn fail(r: &Obj, error: &str) {
    finish(r, Err(error.into()))
}
pub(super) fn hold(r: &Obj) {
    if let Some(r) = r.state::<Request>() {
        r.is_held.set(true)
    }
}

pub(super) fn spawn(r: &Obj, options: &Value) {
    let Some((s, state)) = waits_in(r).filter(|(_, state)| state.runs.get() == Runs::No) else { return };
    if *r.string(request::NAME) != *"process" {
        return r.warn("Only a `process` request can be answered with spawn().");
    }
    let options = match spawn::options(r, options) {
        Ok(options) => options,
        Err(why) => return fail(r, &why),
    };
    // Reading the options can have run anything.
    if waits_in(r).is_none_or(|(_, state)| state.runs.get() != Runs::No) {
        return;
    }
    let is_tracked = options.detached && options.tracked;
    if !options.detached || is_tracked {
        if s.programs.borrow().len() >= MAX_PROCESSES {
            return fail(r, "too many running processes");
        }
        s.programs.borrow_mut().push(Program { call: state.call.get(), is_tracked });
    }
    state.is_held.set(true);
    state.runs.set(if options.detached { Runs::Detached } else { Runs::Attached });
    s.order(Order::Spawn { call: state.call.get(), options });
    if is_tracked && let Some(o) = s.owner() {
        count_tracked(&o, &s)
    }
}

/// The host has answered a call, or the worker has given it up.
fn answered(o: &Obj, s: &Session, call: u64, failed: bool) {
    let request = {
        let mut requests = s.requests.borrow_mut();
        let at = requests.iter().position(|(c, _)| *c == call);
        at.map(|at| requests.remove(at).1)
    };
    let goes_on = !failed && s.programs.borrow().iter().any(|p| p.call == call && p.is_tracked);
    if let Some(r) = request.as_ref().and_then(there) {
        r.set(request::PENDING, false);
        r.destroy_later();
    }
    if !goes_on {
        end_program(o, s, call)
    }
}
fn end_program(o: &Obj, s: &Session, call: u64) {
    s.programs.borrow_mut().retain(|p| p.call != call);
    if !s.has_ended() && !o.is_ending() {
        count_tracked(o, s)
    }
}
fn count_tracked(o: &Obj, s: &Session) {
    let count = s.programs.borrow().iter().filter(|p| p.is_tracked).count();
    o.set_quiet(own::TRACKED, count as f64);
    if let Some(sandbox) = state(o) {
        tell_new(o, sandbox, own::TRACKED)
    }
}
