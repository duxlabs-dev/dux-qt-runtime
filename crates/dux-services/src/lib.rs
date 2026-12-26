//! What the runtime does without QML or drawing, as plain Rust.
//!
//! A service that blocks does so on its own thread. The owner starts it with a [`Waker`], is woken when events are
//! waiting, and takes them with `drain()` on its own thread. Nothing here is global but the crash handler, the queue of
//! [`replace`] and the count of status items: an [`Env`](env::Env), a [`Logger`](log::Logger) and
//! [`RuntimeDir`](paths::RuntimeDir) are values the owner passes on.

#[cfg(target_os = "linux")]
pub mod bluetooth;
pub mod cli;
#[cfg(target_os = "linux")]
pub mod compositor;
#[cfg(target_os = "linux")]
pub mod crash;
#[cfg(target_os = "linux")]
mod dbus;
pub mod debuginfo;
pub mod desktop;
pub mod env;
pub mod filelock;
#[cfg(target_os = "linux")]
pub mod greetd;
pub mod icons;
pub mod instance;
pub mod io;
pub mod ipc;
pub mod launch;
pub mod log;
#[cfg(target_os = "linux")]
pub mod model;
#[cfg(target_os = "linux")]
pub mod mpris;
#[cfg(target_os = "linux")]
pub mod network;
#[cfg(target_os = "linux")]
pub mod notifications;
#[cfg(target_os = "linux")]
pub mod pam;
pub mod paths;
pub mod pictures;
#[cfg(target_os = "linux")]
pub mod pipewire;
#[cfg(target_os = "linux")]
pub mod polkit;
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(target_os = "linux")]
pub mod power_profiles;
pub mod qt;
pub mod quantizer;
pub mod replace;
pub mod service;
pub mod spring;
#[cfg(target_os = "linux")]
pub mod status_item;
#[cfg(target_os = "linux")]
pub mod tray;
#[cfg(target_os = "linux")]
pub mod upower;
pub mod variant;
#[cfg(windows)]
pub mod windows;
#[cfg(target_os = "linux")]
mod worker;

pub use service::Waker;
