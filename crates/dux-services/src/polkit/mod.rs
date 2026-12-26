//! An authentication agent for polkit: asks the user for a password when a program wants to do more than it may.
//!
//! Ported from src/services/polkit/{agentimpl,flow,identity,listener,qml}.cpp of dux-qt-runtime (LGPL-3.0-only), with
//! the parts of polkitagentlistener.c of polkit (LGPL-2.0-or-later) that they need.

mod helper;

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub use helper::HelperPaths;
use helper::{Helper, Line};
use nix::unistd::{Gid, Group, Uid, User};
use rune_dbus::{Message, MethodError, fdo};

use crate::dbus::{
    Answer, Bus, BusKind, Call, Interface, ObjectPath, Remote, State, Target, Value, answer, error_text, spawn,
};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel, observed};

const POLKIT: Category = Category::new("quickshell.service.polkit", Level::Warning);
const LISTENER: Category = Category::new("quickshell.service.polkit.listener", Level::Warning);
const FLOW: Category = Category::new("quickshell.service.polkit.state", Level::Warning);

const SERVICE: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY: &str = "org.freedesktop.PolicyKit1.Authority";
const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";

pub const DEFAULT_PATH: &str = "/org/quickshell/PolkitAgent";

/// A user or group that may authenticate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub id: u32,
    /// The number if there is no name.
    pub name: String,
    /// The full name, or the same as the name.
    pub display_name: String,
    pub is_group: bool,
}

/// What a program wants to be allowed to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthRequest {
    /// Tells requests apart.
    pub cookie: String,
    pub message: String,
    pub icon_name: String,
    pub action_id: String,
    /// Never empty. The first is selected.
    pub identities: Vec<Identity>,
}

observed! {
    /// How far the current request is.
    pub struct AuthFlow / AuthFlowChange {
        /// The index in the identities of the request.
        selected_identity / SelectedIdentity: usize = 0,
        is_response_required / IsResponseRequired: bool = false,
        input_prompt / InputPrompt: String = String::new(),
        /// Whether what the user types may be shown.
        response_visible / ResponseVisible: bool = false,
        supplementary_message / SupplementaryMessage: String = String::new(),
        supplementary_is_error / SupplementaryIsError: bool = false,
        /// Whether it failed at least once.
        failed / Failed: bool = false,
        is_cancelled / IsCancelled: bool = false,
        is_successful / IsSuccessful: bool = false,
        is_completed / IsCompleted: bool = false,
    }
}

/// There is one request at a time. Others wait for it.
#[derive(Clone, Debug, PartialEq)]
pub enum PolkitEvent {
    RegisteredChanged(bool),
    RequestStarted(AuthRequest),
    FlowChanged(AuthFlowChange),
    AuthenticationSucceeded,
    /// The user is asked again.
    AuthenticationFailed,
    /// By polkit, not the user.
    RequestCancelled,
    /// The last of a request.
    RequestFinished,
}

pub struct PolkitAgent {
    remote: Remote<Service>,
    events: Receiver<PolkitEvent>,
}

impl PolkitAgent {
    /// `path` is where the agent is on the bus, usually [`DEFAULT_PATH`].
    pub fn start(env: &Env, logger: &Logger, path: &str, helper: HelperPaths, waker: Waker) -> Self {
        let (events, receiver) = channel(waker);
        let (path, agent_env) = (path.to_owned(), env.clone());
        let remote = spawn(
            "polkit",
            BusKind::System,
            env,
            logger,
            |bus| Service::new(bus, events, agent_env, path, helper),
            |logger| log!(logger, POLKIT, Warning, "Could not connect to DBus. The polkit agent will not work."),
        );
        Self { remote, events: receiver }
    }

    pub fn drain(&self) -> impl Iterator<Item = PolkitEvent> {
        self.events.try_iter()
    }

    fn flow(&self, cookie: &str, command: impl FnOnce(&mut Service, &mut Bus<Service>) + Send + 'static) {
        let cookie = cookie.to_owned();
        self.remote.run(move |state, bus| {
            // It may have ended since.
            if state.active.as_ref().is_some_and(|active| active.pending.request.cookie == cookie) {
                command(state, bus);
            }
        });
    }

    /// Answers the prompt of the current request.
    pub fn submit(&self, cookie: &str, response: &str) {
        let response = response.to_owned();
        self.flow(cookie, move |state, bus| {
            let Some(active) = &mut state.active else { return };
            log!(bus.logger, FLOW, Debug, "submitting response to authentication request");
            if let Some(helper) = &mut active.helper
                && let Err(error) = helper.respond(&response)
            {
                log!(bus.logger, FLOW, Warning, "Could not answer the polkit helper: {error}");
            }
            active.clear_prompt();
        });
    }

    /// The user doesn't want to.
    pub fn cancel(&self, cookie: &str) {
        self.flow(cookie, |state, bus| state.cancel_active(bus, "Authentication request cancelled by user.", false));
    }

    /// Starts over with another identity.
    pub fn select_identity(&self, cookie: &str, index: usize) {
        self.flow(cookie, move |state, bus| {
            if let Some(active) = &mut state.active
                && index < active.pending.request.identities.len()
                && index != active.flow.selected_identity
            {
                active.flow.selected_identity = index;
                state.start_helper(bus);
            }
        });
    }
}

struct Pending {
    request: AuthRequest,
    call: Call,
}

struct Active {
    pending: Pending,
    flow: AuthFlow,
    known: AuthFlow,
    helper: Option<Helper>,
    /// Which helper it is: what an earlier one said may still be on its way.
    helper_id: u64,
    /// Whether the helper asked something.
    asked: bool,
    started: Instant,
}

impl Active {
    fn clear_prompt(&mut self) {
        self.flow.is_response_required = false;
        self.flow.input_prompt.clear();
        self.flow.response_visible = false;
    }
}

struct Service {
    events: EventSender<PolkitEvent>,
    env: Env,
    path: String,
    helper: HelperPaths,
    /// Who may ask us.
    authority: Option<String>,
    registered: bool,
    active: Option<Active>,
    queue: VecDeque<Pending>,
}

const INTERFACE: Interface<Service> = Interface {
    name: AGENT,
    xml: r#"
    <method name="BeginAuthentication">
      <arg type="s" name="action_id" direction="in"/>
      <arg type="s" name="message" direction="in"/>
      <arg type="s" name="icon_name" direction="in"/>
      <arg type="a{ss}" name="details" direction="in"/>
      <arg type="s" name="cookie" direction="in"/>
      <arg type="a(sa{sv})" name="identities" direction="in"/>
    </method>
    <method name="CancelAuthentication">
      <arg type="s" name="cookie" direction="in"/>
    </method>
"#,
    methods: &[("BeginAuthentication", "sssa{ss}sa(sa{sv})"), ("CancelAuthentication", "s")],
    call: |state, bus, method, call, message| {
        if state.authority.as_ref() != Some(&call.sender) {
            let message = "Only polkit may ask for authentication";
            return Answer::Error(MethodError::custom(fdo::ERR_ACCESS_DENIED, message));
        }
        let result = match method {
            "BeginAuthentication" => state.begin(bus, call, message),
            _ => state.cancel_authentication(bus, message),
        };
        result.unwrap_or_else(|error| Answer::Error(error.into()))
    },
    properties: &[],
    get: |_, _| Value::Bool(false),
};

type Identities = Vec<(String, HashMap<String, Value>)>;

fn identity(kind: &str, details: &HashMap<String, Value>) -> Option<Identity> {
    let number = |name: &str| details.get(name)?.as_u32();
    match kind {
        "unix-user" => {
            let id = number("uid")?;
            let user = User::from_uid(Uid::from_raw(id)).ok().flatten();
            let name = user.as_ref().map(|user| user.name.clone()).filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| id.to_string());
            let full = user.map(|user| user.gecos.to_string_lossy().into_owned()).filter(|name| !name.is_empty());
            Some(Identity { id, display_name: full.unwrap_or_else(|| name.clone()), name, is_group: false })
        }
        "unix-group" => {
            let id = number("gid")?;
            let group = Group::from_gid(Gid::from_raw(id)).ok().flatten();
            let name = group.map(|group| group.name).filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| id.to_string());
            Some(Identity { id, display_name: name.clone(), name, is_group: true })
        }
        // Such as netgroups.
        _ => None,
    }
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<PolkitEvent>, env: Env, path: String, helper: HelperPaths) -> Self {
        bus.export(&path, INTERFACE);
        bus.follow_name(
            SERVICE,
            |_, bus| log!(bus.logger, POLKIT, Warning, "polkit is not running. The agent registers once it is."),
            |state, bus, running| {
                if running {
                    bus.name_owner(SERVICE, |state, bus, owner| {
                        state.authority = owner;
                        state.find_session(bus);
                    });
                } else {
                    state.authority = None;
                    state.set_registered(false);
                    // It has forgotten what it asked.
                    state.queue.clear();
                    state.cancel_active(bus, "polkit has stopped", true);
                }
            },
        );
        Self { events, env, path, helper, authority: None, registered: false, active: None, queue: VecDeque::new() }
    }

    fn set_registered(&mut self, registered: bool) {
        if self.registered != registered {
            self.registered = registered;
            self.events.send(PolkitEvent::RegisteredChanged(registered));
        }
    }

    /// Finds the login session we are in, or the graphical one of the user if we are in none, as systemd's user
    /// services are.
    fn find_session(&mut self, bus: &mut Bus<Self>) {
        let manager = Target::new(LOGIND, LOGIND_PATH, LOGIND_MANAGER);
        bus.call_for(&manager, "GetSessionByPID", &(std::process::id(),), |_, bus, session| match session {
            Ok((session,)) => {
                let session: ObjectPath = session;
                let session = Target::new(LOGIND, session.as_str(), "org.freedesktop.login1.Session");
                bus.get_property(&session, "Id", |state, bus, id| {
                    let id = id.as_ref().ok().and_then(Value::as_str).map(str::to_owned);
                    state.register(bus, id);
                });
            }
            Err(_) => {
                let manager = Target::new(LOGIND, LOGIND_PATH, LOGIND_MANAGER);
                let user = rustix::process::getuid().as_raw();
                bus.call_for(&manager, "GetUser", &(user,), |state, bus, user| match user {
                    Ok((user,)) => {
                        let user: ObjectPath = user;
                        let user = Target::new(LOGIND, user.as_str(), "org.freedesktop.login1.User");
                        bus.get_property(&user, "Display", |state, bus, display| {
                            // Its name and object.
                            let id = display.as_ref().ok().and_then(|display| display.as_struct()?.first()?.as_str());
                            state.register(bus, id.map(str::to_owned));
                        });
                    }
                    Err(_) => state.register(bus, None),
                });
            }
        });
    }

    fn register(&mut self, bus: &mut Bus<Self>, session: Option<String>) {
        let session =
            session.filter(|id| !id.is_empty()).or_else(|| self.env.non_empty("XDG_SESSION_ID").map(Into::into));
        let Some(session) = session else {
            log!(bus.logger, LISTENER, Warning, "failed to create subject for listener: we are in no login session");
            log!(bus.logger, POLKIT, Warning, "failed to register listener on path {}", self.path);
            return;
        };
        let path = match ObjectPath::new(self.path.as_str()) {
            Ok(path) => path.to_string(),
            Err(error) => {
                log!(bus.logger, POLKIT, Warning, "failed to register listener on path {}: {error}", self.path);
                return;
            }
        };
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| self.env.non_empty(name));
        let locale = locale.unwrap_or("en_US.UTF-8").to_owned();
        let details = HashMap::from([("session-id", Value::from(session))]);
        let body = (("unix-session", details), locale, path);
        let authority = Target::new(SERVICE, AUTHORITY_PATH, AUTHORITY);
        bus.call(&authority, "RegisterAuthenticationAgent", &body, |state, bus, reply| match reply {
            Ok(_) => state.set_registered(true),
            Err(error) => {
                log!(bus.logger, LISTENER, Warning, "failed to register listener: {}", error_text(&error));
                log!(bus.logger, POLKIT, Warning, "failed to register listener on path {}", state.path);
            }
        });
    }

    fn begin(&mut self, bus: &mut Bus<Self>, call: &Call, message: &Message) -> Result<Answer, rune_dbus::Error> {
        type Body = (String, String, String, HashMap<String, String>, String, Identities);
        let (action_id, message, icon_name, _, cookie, offered) = message.decode_body::<Body>()?;
        log!(bus.logger, POLKIT, Debug, "incoming authentication request for action {action_id}");
        let mut identities = Vec::new();
        for (kind, details) in &offered {
            if let Some(identity) = identity(kind, details)
                && !identities.contains(&identity)
            {
                identities.push(identity);
            }
        }
        if identities.is_empty() {
            log!(
                bus.logger,
                POLKIT,
                Warning,
                "no supported identities available for authentication request, cancelling."
            );
            let message = "Error requesting authentication: no supported identities available.";
            return Ok(Answer::Error(MethodError::custom(CANCELLED, message)));
        }
        let request = AuthRequest { cookie, message, icon_name, action_id, identities };
        self.queue.push_back(Pending { request, call: call.clone() });
        self.start_next(bus);
        Ok(Answer::Later)
    }

    fn cancel_authentication(&mut self, bus: &mut Bus<Self>, message: &Message) -> Result<Answer, rune_dbus::Error> {
        let (cookie,) = message.decode_body::<(String,)>()?;
        log!(bus.logger, POLKIT, Debug, "cancelling authentication request from agent");
        if self.active.as_ref().is_some_and(|active| active.pending.request.cookie == cookie) {
            self.cancel_active(bus, "Authentication request cancelled by agent.", true);
        } else if let Some(index) = self.queue.iter().position(|pending| pending.request.cookie == cookie) {
            if let Some(pending) = self.queue.remove(index) {
                bus.reply_error(&pending.call, MethodError::custom(CANCELLED, "Authentication request was cancelled"));
            }
        } else {
            let message = format!("No pending authentication request for cookie '{cookie}'");
            return Ok(Answer::Error(MethodError::custom(FAILED, message)));
        }
        Ok(answer(&()))
    }

    fn start_next(&mut self, bus: &mut Bus<Self>) {
        if self.active.is_some() {
            return;
        }
        let Some(pending) = self.queue.pop_front() else { return };
        let request = &pending.request;
        log!(bus.logger, POLKIT, Debug, "activating authentication request for action {}", request.action_id);
        self.events.send(PolkitEvent::RequestStarted(request.clone()));
        self.active = Some(Active {
            pending,
            flow: AuthFlow::default(),
            known: AuthFlow::default(),
            helper: None,
            helper_id: 0,
            asked: false,
            started: Instant::now(),
        });
        self.start_helper(bus);
    }

    /// Starts to authenticate the selected identity. What there was before is dropped.
    fn start_helper(&mut self, bus: &mut Bus<Self>) {
        let Some(active) = &mut self.active else { return };
        active.helper = None;
        active.asked = false;
        active.clear_prompt();
        active.started = Instant::now();
        let id = bus.next_id();
        active.helper_id = id;
        let request = &active.pending.request;
        let identity = &request.identities[active.flow.selected_identity];
        log!(bus.logger, FLOW, Debug, "setting up session for identity {}", identity.name);
        if identity.is_group {
            // polkit asks for the members of a group instead, and its helper knows only users.
            log!(bus.logger, FLOW, Warning, "The group {} can't authenticate", identity.name);
            active.flow.failed = true;
            self.events.send(PolkitEvent::AuthenticationFailed);
            return;
        }
        let remote = bus.remote();
        let heard = move |line| {
            remote.run(move |state: &mut Self, bus| {
                if state.active.as_ref().is_some_and(|active| active.helper_id == id) {
                    state.heard(bus, line);
                }
            })
        };
        match Helper::start(&self.helper, &identity.name, &request.cookie, heard) {
            Ok(helper) => active.helper = Some(helper),
            Err(error) => {
                log!(bus.logger, FLOW, Warning, "Could not start the polkit helper: {error}");
                // Let the agent see the new flow before finishing it. A queue of
                // requests with no helper must not recurse through start_next.
                bus.after(Duration::ZERO, move |state, bus| {
                    if state.active.as_ref().is_some_and(|active| active.helper_id == id) {
                        state.give_up(bus);
                    }
                });
            }
        }
    }

    fn heard(&mut self, bus: &mut Bus<Self>, line: Line) {
        let Some(active) = &mut self.active else { return };
        match line {
            Line::Prompt { text, echo } => {
                active.asked = true;
                active.flow.is_response_required = true;
                active.flow.input_prompt = text;
                active.flow.response_visible = echo;
            }
            Line::Error(text) => {
                active.flow.supplementary_message = text;
                active.flow.supplementary_is_error = true;
            }
            Line::Info(text) => {
                active.flow.supplementary_message = text;
                active.flow.supplementary_is_error = false;
            }
            Line::Finished { success: true } => {
                active.flow.is_successful = true;
                active.flow.is_completed = true;
                bus.reply(&active.pending.call, &());
                self.show_flow();
                self.events.send(PolkitEvent::AuthenticationSucceeded);
                self.finish(bus);
            }
            Line::Finished { success: false } => self.helper_failed(bus),
        }
    }

    fn helper_failed(&mut self, bus: &mut Bus<Self>) {
        let Some(active) = &mut self.active else { return };
        active.helper = None;
        active.clear_prompt();
        active.flow.failed = true;
        // A slow session may have waited for a fingerprint or hardware key.
        if !active.asked && active.started.elapsed() < Duration::from_secs(1) {
            self.give_up(bus);
            return;
        }
        self.show_flow();
        self.events.send(PolkitEvent::AuthenticationFailed);
        self.start_helper(bus);
    }

    fn give_up(&mut self, bus: &mut Bus<Self>) {
        let Some(active) = &mut self.active else { return };
        active.flow.failed = true;
        active.flow.is_completed = true;
        bus.reply_error(&active.pending.call, MethodError::custom(CANCELLED, "Could not start authentication."));
        self.finish(bus);
    }

    fn cancel_active(&mut self, bus: &mut Bus<Self>, reason: &str, by_polkit: bool) {
        let Some(active) = &mut self.active else { return };
        log!(bus.logger, FLOW, Debug, "{reason}");
        active.flow.is_cancelled = true;
        active.flow.is_completed = true;
        bus.reply_error(&active.pending.call, MethodError::custom(CANCELLED, reason));
        if by_polkit {
            self.show_flow();
            self.events.send(PolkitEvent::RequestCancelled);
        }
        self.finish(bus);
    }

    fn finish(&mut self, bus: &mut Bus<Self>) {
        self.show_flow();
        if self.active.take().is_some() {
            self.events.send(PolkitEvent::RequestFinished);
        }
        self.start_next(bus);
    }

    fn show_flow(&mut self) {
        if let Some(active) = &mut self.active {
            for change in active.known.changes_to(&active.flow) {
                self.events.send(PolkitEvent::FlowChanged(change));
            }
            active.known = active.flow.clone();
        }
    }
}

impl State for Service {
    fn settle(&mut self, _: &mut Bus<Self>) {
        self.show_flow();
    }
}
