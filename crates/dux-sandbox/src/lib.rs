//! Sandboxed workers: processes that run QML nobody has checked.
//!
//! The process with the user's rights is called the shell here, the confined one the worker. In the shell one thread,
//! the [`host`], reads all that workers send: their control channels, their windows ([`server`]), the output of programs
//! that run for them and their network connections. The user interface talks to it in messages and never waits for it.
//!
//! Ported from `src/sandbox` of the C++ dux-qt-runtime.
#![cfg(target_os = "linux")]

pub mod channel;
pub mod confine;
pub mod files;
mod follow;
pub mod host;
pub mod launch;
pub mod process;
pub mod program;
pub mod proxy;
pub mod reactor;
pub mod relay;
pub mod server;
mod socket;
pub mod spawn;
pub mod window;
pub mod worker;
