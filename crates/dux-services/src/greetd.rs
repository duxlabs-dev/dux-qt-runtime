//! Logging a user in through greetd, for greeters.
//!
//! Ported from src/services/greetd/connection.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::io::{self, Write};
use std::sync::mpsc::Receiver;

use serde_json::{Value, json};

use crate::env::Env;
use crate::io::Io;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::worker::{Connection, Following, Stream, Tasks, Worker, connect_now, follow, start};

const GREETD: Category = Category::new("quickshell.service.greetd", Level::Debug);

/// More than any message, so that a peer that is no greetd can't have us wait for the rest of one.
const MAX_LENGTH: u32 = 1 << 20;

named_enum! {
    pub enum GreetdState: u8 {
        Inactive = 0 => "Inactive",
        Authenticating = 1 => "Authenticating",
        ReadyToLaunch = 2 => "Ready to Launch",
        Launching = 3 => "Launching",
        Launched = 4 => "Launched",
    }
}

observed! {
    pub struct GreetdStatus / GreetdChange {
        /// Whether there is a greetd to talk to.
        available / Available: bool = false,
        state / State: GreetdState = GreetdState::Inactive,
        user / User: String = String::new(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GreetdEvent {
    Changed(GreetdChange),
    AuthMessage {
        message: String,
        /// Something went wrong, but it goes on.
        error: bool,
        /// It goes on after [`Greetd::respond`].
        response_required: bool,
        /// Whether the response may be shown.
        echo_response: bool,
    },
    /// A wrong password, for example. The session is over.
    AuthFailure(String),
    ReadyToLaunch,
    /// The greeter should end now.
    Launched,
    Error(String),
}

pub struct Greetd {
    worker: Option<Worker<Service>>,
    events: Receiver<GreetdEvent>,
}

impl Greetd {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let path = env.non_empty("GREETD_SOCK").map(str::to_owned);
        let service_logger = logger.clone();
        let init = move |io: &Io, tasks: &Tasks<Service>| Service::new(io, tasks, path, service_logger, sender);
        Self { worker: start(env.io(), logger, &GREETD, init, Service::settle), events }
    }

    pub fn drain(&self) -> impl Iterator<Item = GreetdEvent> {
        self.events.try_iter()
    }

    fn run(&self, command: impl FnOnce(&mut Service) + Send + 'static) {
        if let Some(worker) = &self.worker {
            worker.run(command);
        }
    }

    /// Starts to authenticate a user.
    pub fn create_session(&self, user: &str) {
        let user = user.to_owned();
        self.run(move |state| {
            if state.connection.is_none() {
                log!(state.logger, GREETD, Critical, "Greetd is not available.");
                return;
            }
            state.now.user = user;
            state.create_session();
        });
    }

    pub fn cancel_session(&self) {
        self.run(Service::cancel_session);
    }

    pub fn respond(&self, response: &str) {
        let response = response.to_owned();
        self.run(move |state| {
            if state.response_required {
                state.response_required = false;
                state.send(&json!({ "type": "post_auth_message_response", "response": response }));
            } else {
                let message = "Cannot respond to greetd as a response is not currently required.";
                log!(state.logger, GREETD, Critical, "{message}");
            }
        });
    }

    /// Starts the session of the user once this program has ended.
    pub fn launch(&self, command: &[String], environment: &[String]) {
        let request = json!({ "type": "start_session", "cmd": command, "env": environment });
        self.run(move |state| {
            if state.now.state == GreetdState::ReadyToLaunch {
                state.now.state = GreetdState::Launching;
                state.send(&request);
            } else {
                let message = "Cannot call launch() as state is not currently ReadyToLaunch.";
                log!(state.logger, GREETD, Critical, "{message}");
            }
        });
    }
}

struct Service {
    logger: Logger,
    events: EventSender<GreetdEvent>,
    connection: Option<Connection>,
    following: Option<Following>,
    now: GreetdStatus,
    known: GreetdStatus,
    response_required: bool,
    pending: u32,
    /// How many of the next responses are to requests from before a session was cancelled.
    cancelled: u32,
}

impl Service {
    fn new(
        io: &Io,
        tasks: &Tasks<Self>,
        path: Option<String>,
        logger: Logger,
        events: EventSender<GreetdEvent>,
    ) -> Self {
        let connect = |path: String| {
            let stream = connect_now(path.as_ref())?;
            let peer = Stream::new(path.into(), message);
            let open = Some(stream.try_clone()?);
            // There is only this one connection.
            let received = |state: &mut Self, text: String| state.receive(&text);
            let following =
                follow(io, tasks, peer, open, |_, _| {}, received, |state, error, _| state.disconnected(error))?;
            io::Result::Ok((Connection(stream), following))
        };
        let (connection, following) = path
            .and_then(|path| {
                let connected = connect(path.clone());
                if let Err(error) = &connected {
                    log!(logger, GREETD, Critical, "Could not connect to greetd at {path}: {error}");
                }
                connected.ok()
            })
            .unzip();
        Self {
            logger,
            events,
            now: GreetdStatus { available: connection.is_some(), ..Default::default() },
            known: GreetdStatus::default(),
            connection,
            following,
            response_required: false,
            pending: 0,
            cancelled: 0,
        }
    }

    fn settle(&mut self) {
        for change in self.known.changes_to(&self.now) {
            self.events.send(GreetdEvent::Changed(change));
        }
        self.known = self.now.clone();
    }

    /// For events that come after what led to them.
    fn tell(&mut self, event: GreetdEvent) {
        self.settle();
        self.events.send(event);
    }

    fn create_session(&mut self) {
        if self.now.state != GreetdState::Inactive || self.connection.is_none() {
            return;
        }
        if self.now.user.is_empty() {
            log!(self.logger, GREETD, Critical, "Cannot activate greetd with unset user.");
            return;
        }
        self.now.state = GreetdState::Authenticating;
        self.send(&json!({ "type": "create_session", "username": self.now.user }));
    }

    fn cancel_session(&mut self) {
        if self.now.state != GreetdState::Inactive {
            self.deactivate();
            self.send(&json!({ "type": "cancel_session" }));
            // They are answered in order.
            self.cancelled = self.pending;
        }
    }

    fn deactivate(&mut self) {
        self.response_required = false;
        self.now.state = GreetdState::Inactive;
    }

    fn send(&mut self, request: &Value) {
        let Some(connection) = &mut self.connection else { return };
        let text = request.to_string();
        let kind = request["type"].as_str().unwrap_or_default();
        if kind == "post_auth_message_response" {
            log!(self.logger, GREETD, Debug, "Sending greetd request: {kind}, <CENSORED>");
        } else {
            log!(self.logger, GREETD, Debug, "Sending greetd request: {text}");
        }
        let length = u32::try_from(text.len()).unwrap_or(u32::MAX).to_ne_bytes();
        match connection.0.write_all(&[&length, text.as_bytes()].concat()) {
            Ok(()) => self.pending += 1,
            Err(error) => self.disconnected(&error),
        }
    }

    fn disconnected(&mut self, error: &io::Error) {
        self.following = None;
        if self.connection.take().is_some() {
            log!(self.logger, GREETD, Critical, "Greetd socket encountered an error and cannot continue: {error}");
            self.now.available = false;
            self.deactivate();
        }
    }

    fn receive(&mut self, response: &str) {
        self.pending = self.pending.saturating_sub(1);
        if self.cancelled != 0 {
            log!(self.logger, GREETD, Debug, "Discarding response to a cancelled session.");
            self.cancelled -= 1;
            return;
        }
        log!(self.logger, GREETD, Debug, "Received greetd response: {response}");
        let json: Value = serde_json::from_str(response).unwrap_or_default();
        let text = |name: &str| json[name].as_str().unwrap_or_default();
        match (text("type"), self.now.state) {
            ("success", GreetdState::Authenticating) => {
                self.now.state = GreetdState::ReadyToLaunch;
                self.tell(GreetdEvent::ReadyToLaunch);
            }
            ("success", GreetdState::Launching) => {
                self.now.state = GreetdState::Launched;
                self.tell(GreetdEvent::Launched);
            }
            ("error", _) => match (text("error_type"), text("description")) {
                ("error", "a session is already being configured") => {
                    log!(self.logger, GREETD, Debug, "Cancelling the session that was in progress to start another.");
                    self.cancel_session();
                    self.create_session();
                }
                ("auth_error", description) => {
                    self.events.send(GreetdEvent::AuthFailure(description.into()));
                    self.cancel_session();
                }
                ("error", description) => {
                    log!(self.logger, GREETD, Warning, "Greetd error occurred: {description}");
                    self.events.send(GreetdEvent::Error(description.into()));
                    self.deactivate();
                }
                _ => self.unexpected(response),
            },
            ("auth_message", _) => {
                let kind = text("auth_message_type");
                self.response_required = matches!(kind, "visible" | "secret");
                self.tell(GreetdEvent::AuthMessage {
                    message: text("auth_message").into(),
                    error: kind == "error",
                    response_required: self.response_required,
                    echo_response: kind != "secret",
                });
                if !self.response_required {
                    self.send(&json!({ "type": "post_auth_message_response" }));
                }
            }
            _ => self.unexpected(response),
        }
    }

    fn unexpected(&mut self, response: &str) {
        log!(self.logger, GREETD, Critical, "Received unexpected greetd response {response}");
        self.cancel_session();
    }
}

fn message(data: &[u8]) -> io::Result<Option<(usize, String)>> {
    let Some((length, rest)) = data.split_first_chunk() else { return Ok(None) };
    let length = u32::from_ne_bytes(*length);
    if length > MAX_LENGTH {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a message is too long"));
    }
    let length = length as usize;
    Ok(rest.get(..length).map(|text| (4 + length, String::from_utf8_lossy(text).into_owned())))
}
