//! Commands from other processes to a running instance, as `qs ipc` and `qs kill` send them.
//!
//! Ported from src/ipc/ipc.cpp of dux-qt-runtime (LGPL-3.0-only).

mod client;
mod message;
mod server;
mod transport;
mod value;

pub use client::{Client, ConnectError, Failed};
pub use message::{
    Answer, ArgParseFailed, Call, CallResponse, Command, Completed, IpcRegistry, Listen, ListenResponse, MAX_ARGUMENTS,
    PropertyResponse, Query, QueryResponse, ReadProperty, WireFunction, WireProperty, WireSignal, WireTarget, answer,
};
pub use server::{Event, Exit, Request, Server};
#[cfg(unix)]
pub use transport::SocketPath;
pub use value::{IpcType, IpcValue};

use crate::log::{Category, Level};

const IPC: Category = Category::new("quickshell.ipc", Level::Warning);
