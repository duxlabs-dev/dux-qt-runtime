//! The `qs` command line.

mod app;
mod commands;
#[cfg(target_os = "linux")]
mod daemon;
mod help;
mod number;
mod options;
mod parse;

pub use commands::{LaunchRequest, Outcome, Output, Program, ToolingRequest};
#[cfg(target_os = "linux")]
pub use daemon::Daemon;
pub use options::{
    CommandState, ConfigState, DebugState, Exit, InstanceState, IpcAction, IpcState, LogState, MiscState, Subcommand,
};
