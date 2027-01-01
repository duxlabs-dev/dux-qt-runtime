//! The worker's end of the programs that a script in the sandbox starts and the shell runs.

use std::io;

use crate::reactor::{Key, Scope, What};
use crate::worker::{ProcessOrder, ProcessReport, ProcessRequest};

/// What the relay has for the shell.
#[derive(Debug)]
pub enum RelayEvent {
    /// A script started a program. `call` is one of [`next_call`](crate::worker::next_call).
    Start {
        call: u64,
        request: ProcessRequest,
    },
    Order {
        call: u64,
        order: ProcessOrder,
    },
}

pub struct Relay {
    _scope: Scope,
}

impl Relay {
    /// Before the worker starts anything that could look for it.
    pub fn new(scope: Scope) -> io::Result<Self> {
        Ok(Self { _scope: scope })
    }

    pub fn happened(&mut self, _key: Key, _what: What, _events: &mut Vec<RelayEvent>) {}

    /// What the shell said of a call, which may have to wait from here on. False if it isn't one of a script's.
    pub fn report(&mut self, _call: u64, _report: &ProcessReport, _events: &mut Vec<RelayEvent>) -> bool {
        false
    }

    /// The worker stopped a process of the sandbox with a SIGSTOP, which may be one that asked for another.
    pub fn stopped(&mut self, _pid: u32, _events: &mut Vec<RelayEvent>) {}
}
