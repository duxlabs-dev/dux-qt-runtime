//! Programs of the user's that the shell runs for a worker, after someone decided that it may.

use std::collections::BTreeMap;

use crate::channel::Stream;
use crate::host::SpawnOptions;
use crate::reactor::{Key, Scope, What};

/// What of a program the worker asked to have. It only gets less by asking for less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streams {
    pub input: bool,
    pub output: bool,
    pub errors: bool,
}

#[derive(Debug)]
pub enum ProcessEvent {
    Started {
        call: u64,
        pid: u32,
    },
    Output {
        call: u64,
        stream: Stream,
        bytes: Vec<u8>,
    },
    /// Whether it keeps up with its input. False before [`ProcessEvent::Started`] for one that gets none.
    InputWanted {
        call: u64,
        wanted: bool,
    },
    /// Last for this call.
    Finished {
        call: u64,
        result: Result<Finished, String>,
    },
    /// One that was started detached and tracked is over.
    TrackedEnded {
        call: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    pub exit_code: i32,
    pub crashed: bool,
    pub timed_out: bool,
}

/// The programs of one worker, by the numbers the host gave the calls.
pub struct Processes {
    _scope: Scope,
    running: BTreeMap<u64, ()>,
}

impl Processes {
    pub fn new(scope: Scope) -> Self {
        Self { _scope: scope, running: BTreeMap::new() }
    }

    /// The worker runs, as a child of this process. Its files can be opened from now on.
    pub fn set_worker(&mut self, _bubblewrap: u32) {}

    /// Starts one. With `detached` the call is over when this returns.
    pub fn spawn(&mut self, _call: u64, _options: SpawnOptions, _streams: Streams) -> Result<(), String> {
        Err("not there yet".into())
    }

    /// Says at once if it is more than the program keeps up with.
    pub fn write(&mut self, _call: u64, _bytes: &[u8], _events: &mut Vec<ProcessEvent>) {}

    pub fn end_input(&mut self, _call: u64) {}

    /// Leaves the output with the program, which then waits to write more.
    pub fn pause(&mut self, _call: u64, _paused: bool) {}

    pub fn signal(&mut self, _call: u64, _signal: i32) {}

    /// Asks it to end, and ends it if it doesn't in a few seconds.
    pub fn stop(&mut self, _call: u64) {}

    /// As [`Processes::stop`] for all that belong to the worker. Nothing more is told of them.
    pub fn stop_all(&mut self) {}

    /// Reads no output of any as long as the worker has enough to take.
    pub fn hold(&mut self, _hold: bool) {}

    pub fn happened(&mut self, _key: Key, _what: What, _events: &mut Vec<ProcessEvent>) {}

    /// Whether nothing is left to look after.
    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }
}
