//! What a desktop's shell asks of its compositor. A part that the compositor lacks answers with `None` or an error.
//!
//! Callbacks run from the event loop, never from inside a call to [`Desktop`].

use std::any::Any;
use std::rc::Rc;
use std::time::Duration;

use crate::{Rect, Window};

/// What was asked for lasts until this is dropped.
pub type Hold = Box<dyn Any>;

pub trait Desktop {
    /// Keeps the screens on while the window shows.
    fn inhibit_idle(&self, window: &dyn Window) -> Option<Hold>;
    /// Tells when nobody has used the input devices for `after`, and when somebody does again. With `respect`, what
    /// keeps the screens on counts as use.
    fn watch_idle(&self, after: Duration, respect: bool, heard: Rc<dyn Fn(bool)>) -> Option<Hold>;
    /// Asks that the compositor's own shortcuts go to the window while it has the keyboard. Tells whether they do.
    fn inhibit_shortcuts(&self, window: &dyn Window, heard: Rc<dyn Fn(bool)>) -> Option<Hold>;

    /// Has the pointer and the keyboard go to chosen windows only, until the user clicks elsewhere. Tells when that
    /// begins and when it ends.
    fn grab_focus(&self, heard: Rc<dyn Fn(bool)>) -> Option<Rc<dyn FocusGrab>>;

    /// Tells of the windows of every program, first of those that are open.
    fn watch_toplevels(&self, list: ToplevelList, heard: Rc<dyn Fn(ToplevelEvent)>) -> Option<Hold>;
    fn ask_toplevel(&self, id: u64, what: ToplevelRequest<'_>);

    /// Whether [`Self::capture`] takes the windows of this list.
    fn can_capture(&self, list: ToplevelList) -> bool;
    /// Makes ready to take pictures of what a screen or a window shows, with the pointer in them or not.
    fn capture(&self, source: CaptureSource, pointer: bool, heard: Rc<dyn Fn(CaptureEvent)>)
    -> Option<Rc<dyn Capture>>;

    /// Tells of all workspaces whenever one changes.
    fn watch_workspaces(&self, heard: Rc<dyn Fn(&Workspaces)>) -> Option<Hold>;
    fn ask_workspace(&self, id: u64, what: WorkspaceRequest);

    /// Locks the session. Its windows open with [`crate::WindowRole::Lock`].
    fn lock(&self, heard: Rc<dyn Fn(LockEvent)>) -> Result<Rc<dyn SessionLock>, String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToplevelList {
    /// Those that can be asked to change. They have no `identifier`.
    Managed,
    /// Those that can be captured. Only their names are known.
    Listed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toplevel {
    pub id: u64,
    pub identifier: String,
    pub app_id: String,
    pub title: String,
    pub parent: Option<u64>,
    /// In the order it entered them.
    pub screens: Vec<u64>,
    pub activated: bool,
    pub maximized: bool,
    pub minimized: bool,
    pub fullscreen: bool,
    /// What Hyprland calls it on its own socket. Comes after the rest.
    pub address: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToplevelEvent {
    /// A new one, or one that changed.
    Changed(Toplevel),
    Closed(u64),
}

#[derive(Clone, Copy, Debug)]
pub enum ToplevelRequest<'a> {
    Activate,
    Close,
    Maximize(bool),
    Minimize(bool),
    /// On this screen, or on one of the compositor's choice.
    Fullscreen(bool, Option<u64>),
    /// Where a window of ours stands for it, or that none does any more.
    Rectangle(&'a dyn Window, Option<Rect>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Screen(u64),
    /// By the id of [`Toplevel`].
    Toplevel(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureEvent {
    /// The texture has a new picture, of this many pixels as it lies there, to be shown turned.
    Frame { size: (u32, u32), turn: Turn },
    /// No more come.
    Stopped,
}

/// How a picture has to be turned to stand upright.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Clockwise, in quarters.
    pub quarters: u8,
    /// Mirrored left to right after that.
    pub mirrored: bool,
}

/// Dropping it ends the grab.
pub trait FocusGrab {
    /// Sets which windows. Those that aren't shown yet are taken in once they are.
    fn over(&self, windows: &[Rc<dyn Window>]);
}

/// Dropping it ends the capture and takes its texture away.
pub trait Capture {
    /// For [`crate::TextureSource::External`], once there was a frame.
    fn texture(&self) -> u64;
    /// Asks for one more picture. It may only come once something changed. Does nothing while one is on its way.
    fn next(&self);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspaces {
    pub groups: Vec<WorkspaceGroup>,
    pub workspaces: Vec<Workspace>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceGroup {
    pub id: u64,
    pub screens: Vec<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub id: u64,
    /// The compositor's own, which may last longer than a session. Often empty.
    pub name_id: String,
    pub name: String,
    pub coordinates: Vec<u32>,
    pub group: Option<u64>,
    pub active: bool,
    pub urgent: bool,
    pub hidden: bool,
    pub can_activate: bool,
    pub can_deactivate: bool,
    pub can_remove: bool,
    pub can_assign: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceRequest {
    Activate,
    Deactivate,
    Remove,
    /// Moves it to the group with this id.
    Assign(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockEvent {
    /// Nothing but the lock's windows shows any more.
    Locked,
    /// The compositor refused, or ended the lock.
    Finished,
}

/// Dropping it leaves the session locked.
pub trait SessionLock {
    fn unlock(&self);
}
