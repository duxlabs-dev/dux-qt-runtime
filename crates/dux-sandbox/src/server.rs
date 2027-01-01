//! The Wayland server a worker's windows are on. Each worker has one of its own, on the host's thread.

pub mod limits;

use std::io;
use std::os::fd::OwnedFd;

use crate::reactor::{Key, Scope, What};
use crate::window::{Gpu, Keyboard, Screen, WindowEvent, WindowOrder};

#[derive(Debug)]
pub struct Settings {
    pub gpu: Option<Gpu>,
    pub layer_surfaces: bool,
    pub screens: Vec<Screen>,
    pub keyboard: Option<Keyboard>,
    pub scale: f64,
    pub windows_hidden: bool,
}

#[derive(Debug)]
pub enum ServerEvent {
    Window(WindowEvent),
    /// The user had the worker copy this.
    Copied(String),
}

/// Why a worker was disconnected, for the log. Empty if it hung up.
#[derive(Debug)]
pub struct Disconnected(pub String);

pub struct Server {
    _scope: Scope,
    _socket: OwnedFd,
}

impl Server {
    pub fn new(scope: Scope, socket: OwnedFd, _settings: Settings) -> io::Result<Self> {
        Ok(Self { _scope: scope, _socket: socket })
    }

    /// Does at most one turn's worth of work, and asks the reactor for another if there is more.
    pub fn happened(&mut self, _key: Key, _what: What, _events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        Ok(())
    }

    /// Leaves what the worker sends where it is, while the user interface has enough to take.
    pub fn hold(&mut self, _hold: bool) -> io::Result<()> {
        Ok(())
    }

    pub fn order(&mut self, _order: WindowOrder, _events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        Ok(())
    }

    /// Answers the frame callbacks up to a commit of a surface.
    pub fn presented(&mut self, _surface: crate::window::Key, _commit: u64) -> Result<(), Disconnected> {
        Ok(())
    }

    pub fn set_keyboard(&mut self, _keyboard: Option<Keyboard>) -> Result<(), Disconnected> {
        Ok(())
    }

    pub fn set_screens(&mut self, _screens: Vec<Screen>) -> Result<(), Disconnected> {
        Ok(())
    }

    /// Dismisses its popups and closes none of its windows.
    pub fn set_windows_hidden(&mut self, _hidden: bool, _events: &mut Vec<ServerEvent>) -> Result<(), Disconnected> {
        Ok(())
    }
}
