//! The shell's side of all workers.
//!
//! [`Worker`] is what the user interface has of one. It sends [`Order`]s and takes [`Event`]s, and neither waits. What
//! they stand for is done on one thread for all workers, which starts with the first and ends when nothing of any is left.

mod hub;
mod outbox;
mod session;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use self::hub::Link;
use crate::launch::LaunchRequest;
use crate::window::{Gpu, Keyboard, Screen, WindowEvent, WindowOrder};

/// A name in a call or a message, in UTF-16 units.
pub const MAX_NAME: usize = 128;
/// Calls that wait for an answer, and the bytes of all of them.
pub const MAX_PENDING: usize = 256;
pub const MAX_PENDING_BYTES: usize = 8 << 20;
/// Programs that run for one worker.
pub const MAX_PROCESSES: usize = 64;

/// All that a worker starts with.
#[derive(Debug)]
pub struct Start {
    pub request: LaunchRequest,
    /// What `SandboxHost.context` is at first: an object.
    pub context: Value,
    /// The GPU it may draw on, which is mounted for it and whose buffers are taken from it. `None` for the processor. Has to
    /// be that with `software_renderer`.
    pub gpu: Option<Gpu>,
    pub screens: Vec<Screen>,
    pub keyboard: Option<Keyboard>,
    /// Of the shell's windows, for a worker's surface that isn't shown yet.
    pub scale: f64,
    pub windows_hidden: bool,
    /// By policy 0.
    pub ipc_targets: bool,
    pub reserved_targets: Vec<String>,
}

/// What the shell wants of a worker. They are done in the order they are sent.
///
/// `call` is a number the host gave it, in [`Event::Call`], and no other call gets: never the one the worker sent, which
/// it could use again while an answer is on its way.
#[derive(Debug)]
pub enum Order {
    /// For `SandboxHost.message`.
    Send {
        name: String,
        data: Value,
    },
    Context(Value),
    /// The answer to a call. Ends what still runs for it.
    Answer {
        call: u64,
        result: Result<Value, String>,
    },
    /// Runs a program for a call named `process`. [`Event::Answered`] follows when the program is over, or started if it
    /// is detached, or couldn't be. Nothing is run if the worker has given the call up by then.
    Spawn {
        call: u64,
        options: SpawnOptions,
    },
    /// A call of the shell's IPC to a target of the worker.
    CallTarget {
        target: String,
        function: String,
        arguments: Vec<String>,
    },
    /// What of the worker's IPC the shell lists. `policy` comes back with the lists made by it: those of an older one are to
    /// be ignored. If it is allowed, what the worker has listed so far is told again.
    Targets {
        policy: u64,
        allowed: bool,
        reserved: Vec<String>,
    },
    Window(WindowOrder),
    /// A frame with that commit or a later one of the surface was given to a screen.
    Presented {
        surface: crate::window::Key,
        commit: u64,
    },
    /// The renderer can't show what the worker draws. Ends the worker.
    Refused {
        reason: String,
    },
    WindowsHidden(bool),
    Keyboard(Option<Keyboard>),
    /// Something else is on the user's clipboard now, by whichever program.
    ClipboardChanged,
    Screens(Vec<Screen>),
}

/// What the shell runs for a worker. Checked against nothing but its form: whoever fills it in has decided.
#[derive(Clone, Debug)]
pub struct SpawnOptions {
    pub command: Vec<String>,
    /// `None` takes a variable away, or with `clear_environment` keeps the shell's.
    pub environment: BTreeMap<String, Option<String>>,
    pub clear_environment: bool,
    /// `/` when there is none.
    pub working_directory: Option<PathBuf>,
    pub timeout: Option<Duration>,
    /// False for a program that gets no input, whatever the worker writes to it.
    pub input: bool,
    pub files: Vec<FileArgument>,
    pub detached: bool,
    pub tracked: bool,
}

impl Default for SpawnOptions {
    fn default() -> Self {
        Self {
            command: Vec::new(),
            environment: BTreeMap::new(),
            clear_environment: false,
            working_directory: None,
            timeout: None,
            input: true,
            files: Vec::new(),
            detached: false,
            tracked: false,
        }
    }
}

/// An argument that names a file as the worker sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileArgument {
    /// Its place in the command.
    pub argument: usize,
    /// The byte of the argument where the path begins. QML counts in UTF-16 units, which its side converts.
    pub from: usize,
    pub mode: FileMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileMode {
    /// A regular file that is there.
    Read,
    /// A regular file, made if it isn't there.
    Write,
    /// A place in a folder, there or not.
    Path,
}

/// What a worker did. Whatever is in one was written by it: check it.
#[derive(Debug)]
pub enum Event {
    /// The process id of its bubblewrap.
    Started {
        pid: u32,
    },
    /// It has confined itself, with this version of Landlock, 0 without one.
    Confined {
        landlock: u32,
    },
    /// Its QML is loaded.
    Ready,
    /// A line it printed. Several are left out if it prints too much.
    Log(String),
    /// Answer it with [`Order::Answer`] or [`Order::Spawn`]. The host has refused those over a limit, and programs the
    /// shell doesn't run for this worker.
    Call {
        call: u64,
        name: String,
        arguments: Value,
    },
    /// The host has answered this one, or the worker doesn't wait for it any more. With an error if it failed: a detached
    /// program without one runs.
    Answered {
        call: u64,
        error: Option<String>,
    },
    Message {
        name: String,
        data: Value,
    },
    /// A program that was asked for with `detached` and `tracked` in this call is over. After its [`Event::Answered`].
    TrackedEnded {
        call: u64,
    },
    /// Names and sizes are checked, and the ones it can't have are left out.
    Targets {
        policy: u64,
        targets: Vec<RemoteTarget>,
    },
    /// The user copied this in one of its windows.
    Copied(String),
    Window(WindowEvent),
    /// Last. `error` is empty if it ended well.
    Ended {
        code: i32,
        error: String,
    },
}

/// An `IpcHandler` in a worker. Its functions return nothing to the one that calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteTarget {
    pub name: String,
    pub functions: Vec<RemoteFunction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFunction {
    pub name: String,
    /// Names and types, as QML has them.
    pub arguments: Vec<(String, String)>,
}

/// Called on any thread when there is something to take. Not again until it was taken.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// One worker. Dropping it ends it at once: nothing more is told of it, and the host cleans up after it.
pub struct Worker {
    link: Arc<Link>,
}

/// What there was to take, and whether there is more, for which the wake comes again.
#[derive(Debug, Default)]
pub struct Taken {
    pub events: Vec<Event>,
    pub more: bool,
}

impl Worker {
    /// An error if it can't be confined as asked. What goes wrong later comes as [`Event::Ended`].
    pub fn start(start: Start, wake: Wake) -> Result<Self, String> {
        let parts = session::Parts::of(start)?;
        Ok(Self { link: hub::add(parts, wake)? })
    }

    pub fn order(&self, order: Order) {
        self.link.order(order);
    }

    /// Some of what it did, in order. A few at a time, so that a busy worker doesn't hold up the user interface.
    pub fn take(&self) -> Taken {
        self.link.take()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.link.let_go();
    }
}
