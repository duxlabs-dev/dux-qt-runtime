//! A D-Bus connection for each service. It waits on the thread of [`Io`] for messages, commands and timers and hands
//! them to the service's state one at a time. Nothing in it waits for a reply; what comes next is a callback.
//!
//! The wire format is rune-dbus's. The parts for services follow src/dbus/bus.cpp of dux-qt-runtime (LGPL-3.0-only).

mod connect;
mod object;
mod properties;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{self, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(crate) use object::{Answer, Call, Interface, answer};
pub(crate) use properties::{Prop, Props, PropsEvent, optional, required};
use rune_dbus::{DecodeBody, EncodeBody, Error, MatchRule, Message, MessageFlags, MessageType};
pub(crate) use rune_dbus::{ObjectPath, Value};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::env::Env;
use crate::io::{Io, Mailbox, Source, WeakMailbox};
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::text::quote;

const DBUS: Category = Category::new("quickshell.dbus", Level::Warning);

const DAEMON: &str = "org.freedesktop.DBus";
const DAEMON_PATH: &str = "/org/freedesktop/DBus";
/// Where the system bus is unless the environment says otherwise.
pub(crate) const SYSTEM_ADDRESS: &str =
    "unix:path=/run/dbus/system_bus_socket;unix:path=/var/run/dbus/system_bus_socket";
/// What Qt and libdbus wait for a reply.
const REPLY_TIMEOUT: Duration = Duration::from_secs(25);
pub(crate) const NO_REPLY: &str = "org.freedesktop.DBus.Error.NoReply";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BusKind {
    Session,
    System,
}

/// What a service keeps on the thread.
pub(crate) trait State: Sized + 'static {
    /// Called when a message, command or timer was handled: tells the owner what changed.
    fn settle(&mut self, _bus: &mut Bus<Self>) {}
}

/// An interface of an object of a peer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Target {
    pub service: Rc<str>,
    pub path: Rc<str>,
    pub interface: &'static str,
}

impl Target {
    pub fn new(service: &str, path: &str, interface: &'static str) -> Self {
        Self { service: service.into(), path: path.into(), interface }
    }

    /// Another interface of the same object.
    pub fn with_interface(&self, interface: &'static str) -> Self {
        Self { interface, ..self.clone() }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}/{}", self.service, self.path, self.interface)
    }
}

type ReplyFn<S> = Box<dyn FnOnce(&mut S, &mut Bus<S>, Result<&Message, Error>)>;
type SignalFn<S> = Rc<dyn Fn(&mut S, &mut Bus<S>, &Message)>;
type TimerFn<S> = Box<dyn FnOnce(&mut S, &mut Bus<S>)>;
type Command<S> = Box<dyn FnOnce(&mut S, &mut Bus<S>) + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SubscriptionId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TimerId(u64);

struct Subscription<S> {
    id: SubscriptionId,
    rule: SignalRule,
    handler: SignalFn<S>,
}

/// Which signals a handler gets. Whatever is None matches everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignalRule {
    pub sender: Option<Rc<str>>,
    pub path: Option<Rc<str>>,
    pub interface: Option<&'static str>,
    pub member: Option<&'static str>,
    /// The first argument, or for `arg0_namespace` a dotted prefix of it.
    pub arg0: Option<Rc<str>>,
    pub arg0_namespace: Option<&'static str>,
}

impl SignalRule {
    pub fn of(target: &Target, member: &'static str) -> Self {
        Self {
            sender: Some(target.service.clone()),
            path: Some(target.path.clone()),
            interface: Some(target.interface),
            member: Some(member),
            ..Self::default()
        }
    }

    fn to_match(&self) -> MatchRule {
        let mut rule = MatchRule::signal();
        if let Some(sender) = &self.sender {
            rule = rule.sender(&**sender);
        }
        if let Some(path) = &self.path {
            rule = rule.path(&**path);
        }
        if let Some(interface) = self.interface {
            rule = rule.interface(interface);
        }
        if let Some(member) = self.member {
            rule = rule.member(member);
        }
        if let Some(arg) = &self.arg0 {
            rule = rule.arg(0, &**arg);
        }
        if let Some(namespace) = self.arg0_namespace {
            rule = rule.arg0namespace(namespace);
        }
        rule
    }
}

/// Who owns a well-known name that a signal is expected from.
struct WatchedName {
    owner: Option<String>,
    uses: usize,
    subscription: SubscriptionId,
}

struct Pending<S> {
    deadline: Instant,
    service: Rc<str>,
    then: ReplyFn<S>,
}

type OwnerReply<S> = Box<dyn FnOnce(&mut S, &mut Bus<S>, Option<String>)>;
type InitialOwners<S> = HashMap<String, Rc<RefCell<Vec<OwnerReply<S>>>>>;

pub(crate) struct Bus<S> {
    pub logger: Logger,
    remote: WeakRemote<S>,
    stream: UnixStream,
    serial: u32,
    output: VecDeque<u8>,
    pending: BTreeMap<u32, Pending<S>>,
    subscriptions: Vec<Subscription<S>>,
    names: HashMap<Rc<str>, WatchedName>,
    initial_owners: Option<InitialOwners<S>>,
    timers: Vec<(Instant, TimerId, TimerFn<S>)>,
    interfaces: Vec<(Rc<str>, Interface<S>)>,
    next_id: Cell<u64>,
}

impl<S: State> Bus<S> {
    pub fn next_id(&self) -> u64 {
        self.next_id.set(self.next_id.get() + 1);
        self.next_id.get()
    }

    /// For threads that the service starts.
    pub fn remote(&self) -> WeakRemote<S> {
        self.remote.clone()
    }

    /// Calls a method. `then` always runs, later, with the reply or an error.
    pub fn call<B: EncodeBody>(
        &mut self,
        target: &Target,
        member: &str,
        body: &B,
        then: impl FnOnce(&mut S, &mut Bus<S>, Result<&Message, Error>) + 'static,
    ) {
        let serial = self.next_serial();
        let message = Message::method_call(
            serial,
            Some(&target.service),
            &target.path,
            Some(target.interface),
            member,
            MessageFlags::NONE,
            body,
        );
        match message.and_then(|m| m.to_wire_bytes()) {
            Ok(bytes) => {
                self.output.extend(bytes);
                self.pending.insert(
                    serial,
                    Pending {
                        deadline: Instant::now() + REPLY_TIMEOUT,
                        service: target.service.clone(),
                        then: Box::new(then),
                    },
                );
            }
            // A bad name or path that a peer gave us.
            Err(error) => {
                self.after(Duration::ZERO, move |state, bus| then(state, bus, Err(error)));
            }
        }
    }

    /// Calls a method and decodes its reply.
    pub fn call_for<B: EncodeBody, R: DecodeBody + 'static>(
        &mut self,
        target: &Target,
        member: &str,
        body: &B,
        then: impl FnOnce(&mut S, &mut Bus<S>, Result<R, Error>) + 'static,
    ) {
        self.call(target, member, body, move |state, bus, reply| {
            then(state, bus, reply.and_then(|message| message.decode_body::<R>()));
        });
    }

    /// Calls a method of the bus itself.
    fn call_daemon<B: EncodeBody, R: DecodeBody + 'static>(
        &mut self,
        member: &str,
        body: &B,
        then: impl FnOnce(&mut S, &mut Bus<S>, Result<R, Error>) + 'static,
    ) {
        self.call_for(&Target::new(DAEMON, DAEMON_PATH, DAEMON), member, body, then);
    }

    pub fn emit<B: EncodeBody>(&mut self, path: &str, interface: &str, member: &str, body: &B) {
        let serial = self.next_serial();
        let message = Message::signal(serial, None, path, interface, member, body);
        self.send(message);
    }

    fn send(&mut self, message: Result<Message, Error>) {
        match message.and_then(|m| m.to_wire_bytes()) {
            Ok(bytes) => self.output.extend(bytes),
            Err(error) => log!(self.logger, DBUS, Warning, "Could not send a message: {error}"),
        }
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        self.serial
    }

    /// Hands every signal that matches to `handler` from now on.
    pub fn subscribe(
        &mut self,
        rule: SignalRule,
        handler: impl Fn(&mut S, &mut Bus<S>, &Message) + 'static,
    ) -> SubscriptionId {
        // The owner has to be known before the first signal can come.
        if let Some(sender) = &rule.sender
            && !is_unique(sender)
            && &**sender != DAEMON
        {
            self.track_name(sender.clone());
        }
        self.add_subscription(rule, handler)
    }

    fn add_subscription(
        &mut self,
        rule: SignalRule,
        handler: impl Fn(&mut S, &mut Bus<S>, &Message) + 'static,
    ) -> SubscriptionId {
        let id = SubscriptionId(self.next_id());
        if !self.subscriptions.iter().any(|s| s.rule == rule) {
            let text = rule.to_match().to_rule_string();
            self.call_daemon::<_, ()>("AddMatch", &(text.clone(),), move |_, bus, result| {
                if let Err(error) = result {
                    log!(bus.logger, DBUS, Warning, "Could not listen for {}: {}", quote(&text), error_text(&error));
                }
            });
        }
        self.subscriptions.push(Subscription { id, rule, handler: Rc::new(handler) });
        id
    }

    pub fn unsubscribe(&mut self, id: SubscriptionId) {
        let Some(index) = self.subscriptions.iter().position(|s| s.id == id) else {
            return;
        };
        let rule = self.subscriptions.remove(index).rule;
        if !self.subscriptions.iter().any(|s| s.rule == rule) {
            self.call_daemon::<_, ()>("RemoveMatch", &(rule.to_match().to_rule_string(),), |_, _, _| {});
        }
        if let Some(sender) = rule.sender
            && let Some(name) = self.names.get_mut(&sender)
        {
            name.uses -= 1;
            if name.uses == 0 {
                let subscription = name.subscription;
                self.names.remove(&sender);
                self.unsubscribe(subscription);
            }
        }
    }

    fn track_name(&mut self, name: Rc<str>) {
        if let Some(watched) = self.names.get_mut(&name) {
            watched.uses += 1;
            return;
        }
        // The owner is kept up to date in `dispatch`, before any handler runs.
        let subscription = self.add_subscription(owner_changed(&name), |_, _, _| {});
        self.names.insert(name.clone(), WatchedName { owner: None, uses: 1, subscription });
        self.name_owner(&name, {
            let name = name.clone();
            move |_, bus, owner| {
                if let (Some(watched), Some(owner)) = (bus.names.get_mut(&name), owner) {
                    watched.owner = Some(owner);
                }
            }
        });
    }

    /// Calls `handler` with the old and the new owner whenever a name changes hands. Empty is nobody.
    pub fn watch_name(
        &mut self,
        name: &str,
        handler: impl Fn(&mut S, &mut Bus<S>, &str, &str) + 'static,
    ) -> SubscriptionId {
        self.add_subscription(owner_changed(name), move |state, bus, message| {
            if let Ok((_, old, new)) = message.decode_body::<(String, String, String)>() {
                handler(state, bus, &old, &new);
            }
        })
    }

    /// Calls `handler` with the name, the old and the new owner for every name in a namespace.
    pub fn watch_names(
        &mut self,
        namespace: &'static str,
        handler: impl Fn(&mut S, &mut Bus<S>, &str, &str, &str) + 'static,
    ) -> SubscriptionId {
        let rule = SignalRule { arg0_namespace: Some(namespace), arg0: None, ..owner_changed("") };
        self.add_subscription(rule, move |state, bus, message| {
            if let Ok((name, old, new)) = message.decode_body::<(String, String, String)>() {
                handler(state, bus, &name, &old, &new);
            }
        })
    }

    pub fn list_names(&mut self, then: impl FnOnce(&mut S, &mut Bus<S>, Vec<String>) + 'static) {
        self.call_daemon::<_, Vec<String>>("ListNames", &(), move |state, bus, names| match names {
            Ok(names) => then(state, bus, names),
            Err(error) => log!(bus.logger, DBUS, Warning, "Could not list names: {}", error_text(&error)),
        });
    }

    pub fn name_owner(&mut self, name: &str, then: impl FnOnce(&mut S, &mut Bus<S>, Option<String>) + 'static) {
        // No incoming messages during initialization. Later calls need a fresh answer.
        let Some(initial) = &mut self.initial_owners else {
            return self.call_daemon::<_, String>("GetNameOwner", &(name,), move |state, bus, owner| {
                then(state, bus, owner.ok())
            });
        };
        let callbacks = initial.entry(name.to_owned()).or_default();
        callbacks.borrow_mut().push(Box::new(then));
        if callbacks.borrow().len() == 1 {
            let callbacks = callbacks.clone();
            self.call_daemon::<_, String>("GetNameOwner", &(name,), move |state, bus, owner| {
                let owner = owner.ok();
                for reply in callbacks.take() {
                    reply(state, bus, owner.clone());
                }
            });
        }
    }

    /// Asks for a name without waiting in line for it.
    pub fn request_name(&mut self, name: &str, then: impl FnOnce(&mut S, &mut Bus<S>, bool) + 'static) {
        use rune_dbus::fdo::*;
        self.call_daemon::<_, u32>("RequestName", &(name, REQUEST_NAME_DO_NOT_QUEUE), move |state, bus, reply| {
            let owned = matches!(reply, Ok(REQUEST_NAME_REPLY_PRIMARY_OWNER) | Ok(REQUEST_NAME_REPLY_ALREADY_OWNER));
            then(state, bus, owned);
        });
    }

    /// Has the bus start a service, if it knows how.
    pub fn launch_service(&mut self, name: &str, then: impl FnOnce(&mut S, &mut Bus<S>, bool) + 'static) {
        log!(self.logger, DBUS, Debug, "Attempting to launch service {}", quote(name));
        let service = name.to_owned();
        self.call_daemon::<_, u32>("StartServiceByName", &(name, 0u32), move |state, bus, reply| {
            match &reply {
                Ok(_) => log!(bus.logger, DBUS, Debug, "Service launch successful for {}", quote(&service)),
                Err(error) => {
                    log!(bus.logger, DBUS, Warning, "Could not launch service {service}: {}", plain_error(error));
                }
            }
            then(state, bus, reply.is_ok());
        });
    }

    /// Tells `changed` whether a name has an owner, now and whenever that changes. False comes only after true, and
    /// `absent` is called instead of the first true if there is none yet.
    pub fn follow_name(
        &mut self,
        name: &str,
        absent: impl FnOnce(&mut S, &mut Bus<S>) + 'static,
        changed: impl Fn(&mut S, &mut Bus<S>, bool) + 'static,
    ) {
        let owner = Rc::new(RefCell::new(None::<String>));
        let update = Rc::new(move |state: &mut S, bus: &mut Bus<S>, new: Option<String>| {
            let old = owner.replace(new.clone());
            if old == new {
                return;
            }
            if old.is_some() {
                changed(state, bus, false);
            }
            if new.is_some() {
                changed(state, bus, true);
            }
        });
        self.watch_name(name, {
            let update = update.clone();
            move |state, bus, _, new| update(state, bus, (!new.is_empty()).then(|| new.to_owned()))
        });
        let initial = move |state: &mut S, bus: &mut Self, owner: Option<String>| match owner {
            Some(_) => update(state, bus, owner),
            None => absent(state, bus),
        };
        // A signal subscription may already be following this name. Read its current
        // owner when the callback runs, since a signal can arrive in between.
        if self.names.get(name).is_some_and(|n| n.owner.is_some()) {
            let name = name.to_owned();
            self.after(Duration::ZERO, move |state, bus| {
                if let Some(watched) = bus.names.get(&*name) {
                    initial(state, bus, watched.owner.clone());
                } else {
                    bus.name_owner(&name, initial);
                }
            });
        } else {
            self.name_owner(name, initial);
        }
    }

    /// The same for a service that is started if it isn't there.
    pub fn follow_service(
        &mut self,
        name: &'static str,
        launch_failed: impl FnOnce(&mut S, &mut Bus<S>) + 'static,
        changed: impl Fn(&mut S, &mut Bus<S>, bool) + 'static,
    ) {
        let launch = move |_: &mut S, bus: &mut Bus<S>| {
            bus.launch_service(name, move |state, bus, launched| {
                if !launched {
                    launch_failed(state, bus);
                }
            });
        };
        self.follow_name(name, launch, changed);
    }

    /// Runs `then` once, after a while.
    pub fn after(&mut self, delay: Duration, then: impl FnOnce(&mut S, &mut Bus<S>) + 'static) -> TimerId {
        let id = TimerId(self.next_id());
        self.timers.push((Instant::now() + delay, id, Box::new(then)));
        id
    }

    pub fn cancel(&mut self, timer: TimerId) {
        self.timers.retain(|(_, id, _)| *id != timer);
    }

    fn dispatch(&mut self, state: &mut S, message: &Message) {
        match message.header.msg_type {
            MessageType::MethodReturn | MessageType::Error => {
                let pending = message.header.reply_serial.and_then(|serial| self.pending.remove(&serial));
                if let Some(Pending { then, .. }) = pending {
                    let error = message.header.msg_type == MessageType::Error;
                    then(state, self, if error { Err(message.into_method_error()) } else { Ok(message) });
                }
            }
            MessageType::MethodCall => self.dispatch_call(state, message),
            MessageType::Signal => self.dispatch_signal(state, message),
        }
        state.settle(self);
    }

    fn dispatch_signal(&mut self, state: &mut S, message: &Message) {
        let sender = message.header.sender.as_deref().unwrap_or_default();
        if sender == DAEMON
            && message.header.member.as_deref() == Some("NameOwnerChanged")
            && let Ok((name, old, new)) = message.decode_body::<(String, String, String)>()
        {
            if let Some(watched) = self.names.get_mut(&*name) {
                watched.owner = (!new.is_empty()).then_some(new);
            }
            // The previous owner can still reply after releasing its name.
            // Finish its calls before subscriptions populate the replacement.
            if !old.is_empty() {
                let retired: Vec<_> = self.pending.extract_if(.., |_, call| *call.service == name).collect();
                for (_, call) in retired {
                    (call.then)(state, self, Err(Error::Io(io::ErrorKind::NotConnected.into())));
                }
            }
        }
        let matching: Vec<_> = self
            .subscriptions
            .iter()
            .filter(|s| {
                self.comes_from(&s.rule, sender) && {
                    // The message names the unique name of who sent it, never the one it was asked for by.
                    let rule = SignalRule { sender: None, ..s.rule.clone() };
                    rule.to_match().matches(message)
                }
            })
            .map(|s| (s.id, s.handler.clone()))
            .collect();
        for (id, handler) in matching {
            // One before it may have dropped it.
            if self.subscriptions.iter().any(|s| s.id == id) {
                handler(state, self, message);
            }
        }
    }

    fn comes_from(&self, rule: &SignalRule, sender: &str) -> bool {
        match &rule.sender {
            None => true,
            Some(name) => &**name == sender || self.names.get(name).is_some_and(|n| n.owner.as_deref() == Some(sender)),
        }
    }

    fn run_timers(&mut self, state: &mut S) {
        let now = Instant::now();
        // Those that a timer adds wait for the next round, or they could keep messages from being read.
        let mut due: Vec<_> = self.timers.extract_if(.., |(at, _, _)| *at <= now).collect();
        due.sort_by_key(|(at, id, _)| (*at, id.0));
        for (_, _, then) in due {
            then(state, self);
            state.settle(self);
        }
        let mut late: Vec<_> = self.pending.iter().filter(|(_, call)| call.deadline <= now).map(|(s, _)| *s).collect();
        late.sort_unstable();
        for serial in late {
            if let Some(Pending { then, .. }) = self.pending.remove(&serial) {
                then(state, self, Err(no_reply()));
                state.settle(self);
            }
        }
    }

    fn next_wake(&self) -> Option<Instant> {
        self.timers.iter().map(|(at, _, _)| *at).chain(self.pending.values().map(|call| call.deadline)).min()
    }

    fn write_output(&mut self) -> io::Result<()> {
        while !self.output.is_empty() {
            let (head, _) = self.output.as_slices();
            match self.stream.write(head) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => _ = self.output.drain(..written),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        // It may have held a picture, and the next message can be hours away.
        self.output = VecDeque::new();
        Ok(())
    }
}

fn owner_changed(name: &str) -> SignalRule {
    SignalRule {
        sender: Some(DAEMON.into()),
        path: Some(DAEMON_PATH.into()),
        interface: Some(DAEMON),
        member: Some("NameOwnerChanged"),
        arg0: Some(name.into()),
        ..SignalRule::default()
    }
}

fn is_unique(name: &str) -> bool {
    name.starts_with(':')
}

fn no_reply() -> Error {
    Error::MethodError { name: NO_REPLY.into(), message: Some("Did not receive a reply in time".into()) }
}

/// An error as Qt prints a QDBusError.
pub(crate) fn error_text(error: &Error) -> String {
    match error {
        Error::MethodError { name, message } => {
            format!("QDBusError({}, {})", quote(name), quote(message.as_deref().unwrap_or_default()))
        }
        error => format!("QDBusError(\"\", {})", quote(&error.to_string())),
    }
}

/// The same without quotes, as some messages have it.
fn plain_error(error: &Error) -> String {
    match error {
        Error::MethodError { name, message } => {
            format!("QDBusError({name}, {})", message.as_deref().unwrap_or_default())
        }
        error => format!("QDBusError(, {error})"),
    }
}

/// What an error says, without its name.
pub(crate) fn error_message(error: &Error) -> String {
    match error {
        Error::MethodError { message, .. } => message.clone().unwrap_or_default(),
        error => error.to_string(),
    }
}

pub(crate) fn is_error(error: &Error, name: &str) -> bool {
    error.error_name() == Some(name)
}

enum Order<S> {
    Connected(Result<UnixStream, Error>),
    Run(Command<S>),
}

/// The owner's end of a service: sends it commands, and stops it when the last one is dropped.
pub(crate) struct Remote<S>(Option<(Mailbox<Order<S>>, Io)>);

/// The same for threads of the service, which don't keep it running.
pub(crate) struct WeakRemote<S>(WeakMailbox<Order<S>>);

impl<S> WeakRemote<S> {
    /// False once the service has stopped.
    pub fn run(&self, command: impl FnOnce(&mut S, &mut Bus<S>) + Send + 'static) -> bool {
        self.0.send(Order::Run(Box::new(command)))
    }
}

impl<S> Clone for WeakRemote<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S> Clone for Remote<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S> Remote<S> {
    pub fn run(&self, command: impl FnOnce(&mut S, &mut Bus<S>) + Send + 'static) {
        if let Some((orders, _)) = &self.0 {
            orders.send(Order::Run(Box::new(command)));
        }
    }
}

/// Runs a service. `init` runs when the bus is connected; `failed` when it can't be. Both and everything after them
/// happen on the thread of the environment's [`Io`].
pub(crate) fn spawn<S: State>(
    name: &'static str,
    kind: BusKind,
    env: &Env,
    logger: &Logger,
    init: impl FnOnce(&mut Bus<S>) -> S + Send + 'static,
    failed: impl FnOnce(&Logger) + Send + 'static,
) -> Remote<S> {
    let start = || -> io::Result<_> {
        let own_logger = logger.clone();
        let orders = env.io().mailbox(move |orders, own| Service {
            name,
            logger: own_logger,
            orders,
            own,
            start: Some((Box::new(init), Box::new(failed))),
            early: Vec::new(),
            running: None,
        })?;
        // The bus may take its time to answer.
        let (env, own) = (env.clone(), orders.downgrade());
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || own.send(Order::Connected(connect::connect(kind, &env))))?;
        Ok(orders)
    };
    match start() {
        Ok(orders) => Remote(Some((orders, env.io().clone()))),
        Err(error) => {
            log!(logger, DBUS, Warning, "Could not start {name}: {error}");
            Remote(None)
        }
    }
}

type Init<S> = Box<dyn FnOnce(&mut Bus<S>) -> S + Send>;
type Failed = Box<dyn FnOnce(&Logger) + Send>;

struct Service<S> {
    name: &'static str,
    logger: Logger,
    orders: Receiver<Order<S>>,
    own: WeakMailbox<Order<S>>,
    /// Taken when it is known whether there is a bus.
    start: Option<(Init<S>, Failed)>,
    /// Commands from before that.
    early: Vec<Command<S>>,
    running: Option<Running<S>>,
}

struct Running<S> {
    bus: Bus<S>,
    state: S,
    input: connect::Frames,
}

impl<S: State> Source for Service<S> {
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.running.as_ref().map(|running| running.bus.stream.as_fd())
    }

    fn writes(&self) -> bool {
        self.running.as_ref().is_some_and(|running| !running.bus.output.is_empty())
    }

    fn due(&self) -> Option<Instant> {
        self.running.as_ref()?.bus.next_wake()
    }

    fn run(&mut self, ready: bool) -> bool {
        // Commands before messages: one sent before the owner saw an event is older than it.
        let quit = loop {
            match self.orders.try_recv() {
                Ok(Order::Connected(stream)) => match stream {
                    Ok(stream) => self.connected(stream),
                    Err(error) => {
                        log!(self.logger, DBUS, Debug, "{}: {}", self.name, error_text(&error));
                        if let Some((_, failed)) = self.start.take() {
                            failed(&self.logger);
                        }
                        return false;
                    }
                },
                Ok(Order::Run(command)) => match &mut self.running {
                    Some(running) => running.run(command),
                    None => self.early.push(command),
                },
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        let Some(running) = &mut self.running else { return !quit };
        match running.step(ready, quit) {
            Ok(()) => !quit,
            Err(error) => {
                running.lost(&error);
                false
            }
        }
    }
}

impl<S: State> Service<S> {
    fn connected(&mut self, stream: UnixStream) {
        let Some((init, _)) = self.start.take() else { return };
        let mut bus = Bus {
            logger: self.logger.clone(),
            remote: WeakRemote(self.own.clone()),
            stream,
            serial: connect::HELLO_SERIAL,
            output: VecDeque::new(),
            pending: BTreeMap::new(),
            subscriptions: Vec::new(),
            names: HashMap::new(),
            initial_owners: Some(HashMap::new()),
            timers: Vec::new(),
            interfaces: Vec::new(),
            next_id: Cell::new(0),
        };
        let mut state = init(&mut bus);
        bus.initial_owners = None;
        state.settle(&mut bus);
        let mut running = Running { bus, state, input: connect::Frames::default() };
        std::mem::take(&mut self.early).into_iter().for_each(|command| running.run(command));
        self.running = Some(running);
    }
}

impl<S: State> Running<S> {
    fn run(&mut self, command: Command<S>) {
        command(&mut self.state, &mut self.bus);
        self.state.settle(&mut self.bus);
    }

    fn step(&mut self, ready: bool, quit: bool) -> Result<(), Error> {
        let Self { bus, state, input } = self;
        bus.run_timers(state);
        if quit {
            return flush(bus);
        }
        if ready {
            let closed = input.fill(&mut bus.stream)?;
            while let Some(message) = input.next()? {
                bus.dispatch(state, &message);
            }
            if closed {
                return Err(Error::Io(io::ErrorKind::UnexpectedEof.into()));
            }
        }
        Ok(bus.write_output()?)
    }

    fn lost(&mut self, error: &Error) {
        let Self { bus, state, .. } = self;
        log!(bus.logger, DBUS, Warning, "Lost the connection to the bus: {error}");
        // Whoever waits for an answer hears that there will be none.
        for Pending { then, .. } in std::mem::take(&mut bus.pending).into_values() {
            then(state, bus, Err(Error::Io(io::ErrorKind::NotConnected.into())));
        }
        state.settle(bus);
    }
}

/// Writes what is left when the service stops, but never waits long for a bus that doesn't read.
fn flush<S: State>(bus: &mut Bus<S>) -> Result<(), Error> {
    let deadline = Instant::now() + Duration::from_secs(1);
    bus.write_output()?;
    while !bus.output.is_empty() && Instant::now() < deadline {
        let timeout = Timespec::try_from(deadline.saturating_duration_since(Instant::now())).ok();
        _ = poll(&mut [PollFd::new(&bus.stream, PollFlags::OUT)], timeout.as_ref());
        bus.write_output()?;
    }
    Ok(())
}

#[test]
fn shared_matches_and_initial_owners() {
    struct Peer;
    impl State for Peer {}
    let io = Io::default();
    let (send, receive) = std::sync::mpsc::channel();
    let (stream, _peer) = UnixStream::pair().unwrap();
    let _orders = io
        .mailbox(move |orders, own| {
            let mut service = Service {
                name: "test",
                logger: Logger::default(),
                orders,
                own,
                start: Some((
                    Box::new(move |bus: &mut Bus<Peer>| {
                        let name = "org.example.Service";
                        let a = bus.watch_name(name, |_, _, _, _| {});
                        let b = bus.watch_name(name, |_, _, _, _| {});
                        bus.name_owner(name, |_, _, _| {});
                        bus.name_owner(name, |_, _, _| {});
                        let both = bus.pending.len();
                        bus.unsubscribe(a);
                        let one = bus.pending.len();
                        bus.unsubscribe(b);
                        send.send((both, one, bus.pending.len())).unwrap();
                        Peer
                    }),
                    Box::new(|_| {}),
                )),
                early: Vec::new(),
                running: None,
            };
            service.connected(stream);
            service
        })
        .unwrap();
    assert_eq!(receive.recv_timeout(Duration::from_secs(5)).unwrap(), (2, 2, 3));
}
