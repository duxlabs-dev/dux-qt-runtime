//! Authenticating users with PAM, for lock screens.
//!
//! Ported from src/services/pam/conversation.cpp and src/services/pam/qml.cpp of dux-qt-runtime (LGPL-3.0-only).

mod ffi;
mod helper;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use nix::unistd::User;
use rustix::process::getppid;

use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel, named_enum};
use crate::worker::Connection;
pub use helper::pam_helper_main;
use helper::{Exit, Report, write_text};

const PAM: Category = Category::new("quickshell.service.pam", Level::Warning);

/// Holds, for a process that is to call [`pam_helper_main`], the id of the one that started it. Its children inherit it
/// and aren't meant.
const HELPS: &str = "__QUICKSHELL_PAM_HELPS";

named_enum! {
    /// How an authentication ended.
    pub enum PamResult: u8 {
        Success = 0 => "Success",
        Failed = 1 => "Failed",
        Error = 2 => "Error occurred while authenticating",
        MaxTries = 3 => "The authentication method has no more attempts available",
    }
}

named_enum! {
    /// Why it could not take place.
    pub enum PamError: u8 {
        StartFailed = 1 => "Failed to start the PAM session",
        TryAuthFailed = 2 => "Failed to try authenticating",
        InternalError = 3 => "Internal error occurred",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PamEvent {
    Message {
        message: String,
        is_error: bool,
        /// It goes on after [`PamConversation::respond`].
        response_required: bool,
        /// Whether the response may be shown.
        response_visible: bool,
    },
    /// `Completed(PamResult::Error)` comes next.
    Error(PamError),
    /// This is the last event.
    Completed(PamResult),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PamConfig {
    pub directory: PathBuf,
    /// The name of a file in it.
    pub config: String,
    /// The user of this process if empty.
    pub user: String,
}

impl Default for PamConfig {
    fn default() -> Self {
        Self { directory: "/etc/pam.d".into(), config: "login".into(), user: String::new() }
    }
}

/// Whether this process was started by [`PamHelper::default`].
pub(crate) fn is_helper(env: &Env) -> bool {
    env.get(HELPS).is_some_and(|by| getppid().is_some_and(|parent| parent.to_string() == by))
}

/// The command of a process that calls [`pam_helper_main`] before anything else.
#[derive(Clone, Debug)]
pub struct PamHelper {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    pub variables: Vec<(OsString, OsString)>,
}

impl Default for PamHelper {
    /// This program, which [`crate::cli::Program::run`] prepares for it. The link still leads to it after an update
    /// has replaced its file, so that the user isn't locked out. The program may be another that loads this library,
    /// which only its own arguments make it do.
    fn default() -> Self {
        Self {
            program: "/proc/self/exe".into(),
            arguments: std::env::args_os().skip(1).collect(),
            variables: vec![(HELPS.into(), std::process::id().to_string().into())],
        }
    }
}

/// One attempt to authenticate, which dropping this aborts.
pub struct PamConversation {
    /// Dropped before the connection, so that its end isn't reported as an error.
    events: Receiver<PamEvent>,
    connection: Option<Connection>,
    response_required: Arc<AtomicBool>,
    logger: Logger,
}

impl PamConversation {
    /// Nothing if the config can't be used, which the log says more about.
    pub fn start(logger: &Logger, config: &PamConfig, helper: &PamHelper, waker: Waker) -> Option<Self> {
        let user = match check(config) {
            Ok(user) => user,
            Err(reason) => {
                log!(logger, crate::log::DEFAULT, Critical, "Cannot start a PamContext because {reason}");
                return None;
            }
        };
        let (sender, events) = channel(waker);
        let response_required = Arc::new(AtomicBool::new(false));
        let started = spawn(logger, config, &user, helper).and_then(|(socket, child)| {
            let reader = Reader {
                socket: socket.try_clone()?,
                child,
                response_required: response_required.clone(),
                logger: logger.clone(),
                events: sender.clone(),
            };
            std::thread::Builder::new().name("pam".into()).spawn(move || reader.run())?;
            Ok(Connection(socket))
        });
        if let Err(error) = &started {
            log!(logger, PAM, Critical, "Failed to create pam subprocess: {error}");
            fail(&sender, PamError::InternalError);
        }
        Some(Self { connection: started.ok(), response_required, logger: logger.clone(), events })
    }

    pub fn drain(&self) -> impl Iterator<Item = PamEvent> {
        self.events.try_iter()
    }

    /// Answers the last message, once.
    pub fn respond(&self, response: &str) {
        let required = self.response_required.swap(false, Ordering::AcqRel);
        let Some(Connection(socket)) = self.connection.as_ref().filter(|_| required) else {
            let message = "PamContext response was ignored as this context does not require one.";
            log!(self.logger, crate::log::DEFAULT, Warning, "{message}");
            return;
        };
        // The socket is empty, and has room for all that is allowed.
        if let Err(error) = write_text(&mut &*socket, response.as_bytes()) {
            log!(self.logger, PAM, Critical, "Failed to write response to subprocess: {error}");
            // Has the other thread report the end.
            _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// Finds the name of the user.
fn check(config: &PamConfig) -> Result<String, String> {
    if !config.directory.is_dir() {
        return Err(format!("specified config directory {:?} is not a directory.", config.directory));
    }
    let file = config.directory.join(&config.config);
    if !file.is_file() {
        return Err(format!("specified config file {file:?} is not a file."));
    }
    let user =
        if config.user.is_empty() { User::from_uid(nix::unistd::getuid()) } else { User::from_name(&config.user) };
    match user {
        Ok(Some(user)) => Ok(user.name),
        Ok(None) => Err(format!("specified user was not found: {:?}", config.user)),
        Err(error) => Err(format!("the user could not be looked up: {error}")),
    }
}

fn spawn(logger: &Logger, config: &PamConfig, user: &str, helper: &PamHelper) -> io::Result<(UnixStream, Running)> {
    let (mut socket, theirs) = UnixStream::pair()?;
    let log = if logger.enabled(&PAM, Level::Debug) { "log" } else { "" };
    // The command has the other end of the socket until it is dropped.
    let mut command = Command::new(&helper.program);
    command.args(&helper.arguments).envs(helper.variables.iter().cloned()).stdin(OwnedFd::from(theirs));
    let child = command.spawn()?;
    drop(command);
    let child = Running(child);
    for text in [OsStr::new(log), config.directory.as_os_str(), OsStr::new(&config.config), OsStr::new(user)] {
        write_text(&mut socket, text.as_bytes())?;
    }
    Ok((socket, child))
}

/// Leaves neither a process nor a zombie.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn fail(events: &EventSender<PamEvent>, error: PamError) {
    events.send(PamEvent::Error(error));
    events.send(PamEvent::Completed(PamResult::Error));
}

struct Reader {
    socket: UnixStream,
    child: Running,
    response_required: Arc<AtomicBool>,
    logger: Logger,
    events: EventSender<PamEvent>,
}

impl Reader {
    fn run(mut self) {
        loop {
            match Report::read(&mut self.socket) {
                Ok(Report::Request { message, is_error, response_required, response_visible }) => {
                    self.response_required.store(response_required, Ordering::Release);
                    let event = PamEvent::Message { message, is_error, response_required, response_visible };
                    if !self.events.send(event) {
                        return;
                    }
                }
                Ok(Report::Exit(exit)) => {
                    log!(self.logger, PAM, Debug, "Subprocess ended with {exit:?}.");
                    match exit {
                        Exit::Success => _ = self.events.send(PamEvent::Completed(PamResult::Success)),
                        Exit::AuthFailed => _ = self.events.send(PamEvent::Completed(PamResult::Failed)),
                        Exit::MaxTries => _ = self.events.send(PamEvent::Completed(PamResult::MaxTries)),
                        Exit::StartFailed => fail(&self.events, PamError::StartFailed),
                        Exit::PamError => fail(&self.events, PamError::TryAuthFailed),
                    }
                    _ = self.child.0.wait();
                    return;
                }
                Err(error) => {
                    // It is meant to end when nobody waits for it any more.
                    if self.events.send(PamEvent::Error(PamError::InternalError)) {
                        log!(self.logger, PAM, Critical, "Failed to read subprocess request: {error}");
                        self.events.send(PamEvent::Completed(PamResult::Error));
                    }
                    return;
                }
            }
        }
    }
}
