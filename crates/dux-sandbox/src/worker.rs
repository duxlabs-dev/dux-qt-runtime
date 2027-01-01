//! The worker's side: how it confines itself, and what its QML has of the shell.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};

use crate::channel::Stream;
use crate::host::RemoteTarget;
use crate::process::{Finished, Streams};

/// The number of a call that no other has.
pub fn next_call() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

/// A program the shell is asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcessRequest {
    pub command: Vec<String>,
    /// `None` takes a variable away.
    pub environment: BTreeMap<String, Option<String>>,
    pub clear_environment: bool,
    pub working_directory: String,
    pub streams: Streams,
    /// Files of the QML code it comes from, the nearest first, at most 16.
    pub callers: Vec<String>,
    pub detached: bool,
}

/// What is done with one that was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessOrder {
    Write(Vec<u8>),
    EndInput,
    Pause(bool),
    Signal(i32),
    /// Nobody listens any more: it is to end.
    Forget,
}

/// What the shell says of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProcessReport {
    Started {
        pid: u32,
    },
    Output {
        stream: Stream,
        bytes: Vec<u8>,
    },
    InputWanted(bool),
    /// Last. An error if it was refused or couldn't start.
    Finished(Result<Finished, String>),
}

/// What the QML does.
#[derive(Debug)]
pub enum Request {
    Call {
        call: u64,
        name: String,
        arguments: Value,
    },
    Message {
        name: String,
        data: Value,
    },
    Process {
        call: u64,
        request: ProcessRequest,
    },
    ToProcess {
        call: u64,
        order: ProcessOrder,
    },
    /// A process that the worker itself started was sent a SIGSTOP.
    Stopped {
        pid: u32,
    },
    Targets(Vec<RemoteTarget>),
    Ready,
    Failed(String),
}

/// What the shell did.
#[derive(Debug)]
pub enum Notice {
    Context(Map<String, Value>),
    Message {
        name: String,
        data: Value,
    },
    Reply {
        call: u64,
        result: Result<Value, String>,
    },
    OfProcess {
        call: u64,
        report: ProcessReport,
    },
    CallTarget {
        target: String,
        function: String,
        arguments: Vec<String>,
    },
    /// The shell is gone: nothing to draw to and nothing to ask.
    Closed,
}

/// What the worker was told before anything of it ran.
#[derive(Clone, Debug, Default)]
pub struct Config {
    pub entry: String,
    pub host_processes: bool,
    /// Empty for all.
    pub host_programs: Vec<String>,
    /// Of the proxy on the worker's loopback.
    pub proxy_port: Option<u16>,
    /// The device number of the render node that is there for it.
    pub gpu: Option<u64>,
}

/// The connection to the shell, for as long as the process runs. Any thread may use it.
pub struct Connection {
    config: Config,
}

static CONNECTION: OnceLock<Connection> = OnceLock::new();

/// `None` in a process that isn't a worker.
pub fn connection() -> Option<&'static Connection> {
    CONNECTION.get()
}

impl Connection {
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The latest the shell set, also if a [`Notice::Context`] of it is still to be taken or was taken by another engine.
    pub fn context(&self) -> Map<String, Value> {
        Map::new()
    }

    /// Calls `wake` on any thread when there is something to take, not again until it was taken. Replaces the one before,
    /// and is called for what is there already.
    pub fn on_notice(&self, _wake: crate::host::Wake) {}

    /// What came since the last time, in order.
    pub fn take(&self) -> Vec<Notice> {
        Vec::new()
    }

    pub fn send(&self, _request: Request) {}

    /// Whether the shell is asked to run this command, and not the sandbox.
    pub fn relays(&self, command: &[String]) -> bool {
        self.config.host_processes && crate::launch::is_host_program(&self.config.host_programs, command)
    }
}

/// Confines this process for good, as `dqr_main` was called for a worker, and connects it. With an exit code if that
/// failed: nothing else may run then. To be called before anything starts a thread or reads a file.
pub fn prepare(_arguments: &[std::ffi::OsString]) -> Result<&'static Connection, i32> {
    Err(70)
}
