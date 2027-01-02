// Ported from dux-qt-runtime (LGPL-3.0-only).
//! Workers: QML that runs confined in a process of its own and draws into the shell.
//!
//! The process, its connection and its windows are [`dux_sandbox`]'s. Here is what QML has of them: in the shell
//! [`types::SANDBOX`] and [`types::SURFACE`], in a worker [`types::HOST`] and [`types::WINDOW`]. Everything that QML can
//! read right after a call is right at once, and the thread that works for the workers only confirms it.
use super::*;
#[cfg(target_os = "linux")]
use dux_engine::{WeakObj, builtin::Level as Said};
#[cfg(target_os = "linux")]
use dux_services::log::{Category, Level, Logger};

#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod layers;
#[cfg(target_os = "linux")]
mod popups;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod spawn;
#[cfg(target_os = "linux")]
mod surface;
/// What the types do.
#[cfg_attr(not(target_os = "linux"), path = "elsewhere.rs")]
mod system;
#[cfg(all(test, target_os = "linux"))]
mod tests;
pub(crate) mod types;
#[cfg_attr(not(target_os = "linux"), path = "alone.rs")]
pub(super) mod worker;

mod playback;

pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Sandbox",
        &[],
        &[
            ("Sandbox", &types::SANDBOX),
            ("SandboxRequest", &types::REQUEST),
            ("SandboxSurface", &types::SURFACE),
            ("SandboxWindow", &types::WINDOW),
            ("SandboxHost", &types::HOST),
            ("PlaybackPosition", &playback::PLAYBACK),
        ],
    );
    system::register(e);
}

/// The application id of a worker's windows that the shell shows inside of itself, by their names.
pub(super) const SURFACE_APP_ID: &str = "dux.sandbox.surface";
#[cfg(target_os = "linux")]
const SHELL: Category = Category::new("quickshell.sandbox", Level::Warning);
#[cfg(target_os = "linux")]
const WORKER: Category = Category::new("quickshell.sandbox.worker", Level::Info);
/// What a worker says of its own end.
#[cfg(target_os = "linux")]
const HOST: Category = Category::new("quickshell.sandbox.host", Level::Warning);

#[cfg(target_os = "linux")]
fn log(e: &Engine, category: &Category, level: Level, text: &str) {
    if let Some(logger) = e.provided::<Logger>() {
        return logger.log(category, level, text);
    }
    let level = match level {
        Level::Debug => Said::Debug,
        Level::Info => Said::Info,
        Level::Warning => Said::Warning,
        Level::Critical | Level::Fatal => Said::Error,
    };
    e.console_log(category.name, level, text)
}

#[cfg(target_os = "linux")]
/// The object, unless it is on its way out.
fn there(o: &WeakObj) -> Option<Obj> {
    o.upgrade().filter(|o| !o.is_ending())
}
