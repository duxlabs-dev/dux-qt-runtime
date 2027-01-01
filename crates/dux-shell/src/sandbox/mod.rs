// Ported from dux-qt-runtime (LGPL-3.0-only).
//! Workers: QML that runs confined in a process of its own and draws into the shell.
//!
//! The process, its connection and its windows are [`dux_sandbox`]'s. Here is what QML has of them: in the shell
//! [`types::SANDBOX`] and [`types::SURFACE`], in a worker [`types::HOST`] and [`types::WINDOW`]. Everything that QML can
//! read right after a call is right at once, and the thread that works for the workers only confirms it.
use super::*;
#[cfg(target_os = "linux")]
use dux_engine::{WeakObj, builtin::Level};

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
const SHELL: &str = "quickshell.sandbox";
#[cfg(target_os = "linux")]
const WORKER: &str = "quickshell.sandbox.worker";

#[cfg(target_os = "linux")]
fn log(e: &Engine, category: &str, level: Level, text: &str) {
    match e.provided::<dux_engine::console::Logger>() {
        Some(logger) => (logger.0)(category, level, text),
        None => e.log(level, text),
    }
}

#[cfg(target_os = "linux")]
/// The object, unless it is on its way out.
fn there(o: &WeakObj) -> Option<Obj> {
    o.upgrade().filter(|o| !o.is_ending())
}
