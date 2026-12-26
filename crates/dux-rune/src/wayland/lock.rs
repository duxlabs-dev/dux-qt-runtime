//! Locking the session.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::rc::Rc;

use dux_scene::{LockEvent, SessionLock, WindowEvent};
use rune_wayland::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use rune_wayland::protocol::{wl_output::WlOutput, wl_surface::WlSurface};
use rune_wayland::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::RunePlatform;
use super::link::{Link, State, optional};
use super::role::{self, Role};
use super::window::{Ask, Cover, Of};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// The compositor hasn't answered yet.
    Asked,
    Locked,
    Finished,
}

pub(crate) struct Lock {
    wl: ExtSessionLockV1,
    phase: Cell<Phase>,
    /// The runtime is done with it.
    left: Cell<bool>,
    heard: RefCell<Rc<dyn Fn(LockEvent)>>,
    /// Of windows that are gone.
    covers: RefCell<Vec<Cover>>,
    platform: std::rc::Weak<RunePlatform>,
}

impl Lock {
    pub fn surface(&self, link: &Link, surface: &WlSurface, on: &WlOutput, of: Of) -> Role {
        Role::Lock(self.wl.get_lock_surface(surface, on, &link.qh, of), self.wl.clone())
    }

    pub fn confirmed(&self) -> bool {
        self.phase.get() == Phase::Locked && !self.left.get()
    }

    pub fn made(&self, role: &Role) -> bool {
        matches!(role, Role::Lock(_, by) if *by == self.wl)
    }

    pub fn keep_cover(&self, cover: Cover) {
        self.covers.borrow_mut().push(cover);
    }

    pub fn take_cover(&self, screen: u64) -> Option<Cover> {
        let mut covers = self.covers.borrow_mut();
        let at = covers.iter().position(|c| c.screen == screen)?;
        Some(covers.remove(at))
    }

    /// Which request ends it depends on the answer, so without one that has to wait.
    fn end(&self) {
        match self.phase.get() {
            Phase::Asked => return,
            Phase::Locked => self.wl.unlock_and_destroy(),
            Phase::Finished => self.wl.destroy(),
        }
        self.covers.borrow_mut().clear();
        if let Some(p) = self.platform.upgrade() {
            p.desk.lock.take();
        }
    }
}

impl SessionLock for Lock {
    fn unlock(&self) {
        if !self.left.replace(true) {
            self.end();
        }
    }
}

impl RunePlatform {
    pub(super) fn lock_session(&self, heard: Rc<dyn Fn(LockEvent)>) -> Result<Rc<Lock>, String> {
        let link = self.link().ok_or("the event loop has ended")?;
        if let Some(lock) = self.desk.lock.borrow().as_ref() {
            // One that was given up before the compositor answered is as good as a new one.
            if lock.phase.get() == Phase::Asked && lock.left.replace(false) {
                lock.heard.replace(heard);
                return Ok(lock.clone());
            }
            return Err("the session is locked already".into());
        }
        let manager: Option<ExtSessionLockManagerV1> = optional(&link.globals, &link.qh, 1);
        let manager = manager.ok_or("the compositor has no ext-session-lock-v1")?;
        self.close_grabbing_popups();
        let wl = manager.lock(&link.qh, ());
        manager.destroy();
        let (phase, left, heard) = (Cell::new(Phase::Asked), Cell::new(false), RefCell::new(heard));
        let lock = Rc::new(Lock { wl, phase, left, heard, covers: RefCell::default(), platform: self.me.clone() });
        *self.desk.lock.borrow_mut() = Some(lock.clone());
        Ok(lock)
    }

    pub(super) fn each_cover(&self, f: impl FnMut(&mut Cover)) {
        if let Some(lock) = &*self.desk.lock.borrow() {
            lock.covers.borrow_mut().iter_mut().for_each(f);
        }
    }

    /// wlroots leaves the keyboard with the grab, and the password would go to the window behind the popup.
    fn close_grabbing_popups(&self) {
        let mut grabbing: Vec<_> = self.windows().iter().filter(|w| w.grabs()).cloned().collect();
        grabbing.sort_by_key(|w| Reverse(role::chain(w.clone()).count()));
        grabbing.iter().for_each(|w| w.later(WindowEvent::CloseRequested));
    }
}

impl Dispatch<ExtSessionLockV1, ()> for State {
    fn event(
        state: &mut Self,
        wl: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let lock = state.platform.desk.lock.borrow().clone();
        let Some(lock) = lock.filter(|l| l.wl == *wl) else { return };
        let told = match event {
            ext_session_lock_v1::Event::Locked => LockEvent::Locked,
            ext_session_lock_v1::Event::Finished => LockEvent::Finished,
            _ => return,
        };
        // One that was locked still ends with an unlock.
        if lock.phase.get() == Phase::Asked {
            lock.phase.set(if told == LockEvent::Locked { Phase::Locked } else { Phase::Finished });
        }
        if lock.left.get() {
            return lock.end();
        }
        let heard = lock.heard.borrow().clone();
        heard(told);
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ext_session_lock_surface_v1::Event::Configure { serial, width, height } = event else { return };
        // What wlroots says when the screen is switched off. No picture has that size, and any other is an error once this
        // is acknowledged.
        if width == 0 || height == 0 {
            return;
        }
        let told = |ask: &mut Ask| (ask.size, ask.serial) = (Some((width as i32, height as i32)), Some(serial));
        match state.platform.alive(of) {
            Some(w) => w.configured(told),
            None => state.platform.each_cover(|c| c.configured(of, told)),
        }
    }
}

delegate_noop!(State: ignore ExtSessionLockManagerV1);
