//! [`Desktop`]: idling and the compositor's shortcuts here, the rest in modules of its own.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dux_scene::*;
use rune_wayland::wp::{
    idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    },
    keyboard_shortcuts_inhibit::zv1::client::{
        zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
        zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
    },
};
use rune_wayland::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::capture::Captures;
use super::hyprland::Hyprland;
use super::link::{Link, State, optional};
use super::lock::Lock;
use super::protocols::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use super::toplevels::Toplevels;
use super::window::Of;
use super::workspaces::Spaces;
use super::{Later, RunePlatform};

/// Numbers what the runtime knows by a number.
pub(crate) fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Runs when the runtime drops its [`Hold`].
struct Guard<F: FnMut()>(F);

impl<F: FnMut()> Drop for Guard<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Who listens to something, by number.
pub(crate) struct Heard<T: ?Sized>(RefCell<BTreeMap<u64, Rc<T>>>);

impl<T: ?Sized> Default for Heard<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T: ?Sized> Heard<T> {
    pub fn add(&self, heard: Rc<T>) -> u64 {
        let id = fresh();
        self.0.borrow_mut().insert(id, heard);
        id
    }

    pub fn remove(&self, id: u64) {
        self.0.borrow_mut().remove(&id);
    }

    pub fn get(&self, id: u64) -> Option<Rc<T>> {
        self.0.borrow().get(&id).cloned()
    }

    pub fn all(&self) -> Vec<Rc<T>> {
        self.0.borrow().values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }
}

/// A global that is bound once somebody asks for it: some make the compositor talk.
pub(crate) struct Lazy<I>(OnceCell<Option<I>>);

impl<I> Default for Lazy<I> {
    fn default() -> Self {
        Self(OnceCell::new())
    }
}

impl<I: rune_wayland::Proxy + 'static> Lazy<I> {
    pub fn get(&self, link: &Link, version: u32) -> Option<&I>
    where
        State: Dispatch<I, ()>,
    {
        self.0.get_or_init(|| optional(&link.globals, &link.qh, version)).as_ref()
    }

    pub fn known(&self) -> Option<&I> {
        self.0.get()?.as_ref()
    }
}

#[derive(Default)]
pub(crate) struct Desk {
    pub idle: Lazy<ZwpIdleInhibitManagerV1>,
    pub shortcuts: Lazy<ZwpKeyboardShortcutsInhibitManagerV1>,
    notifier: Lazy<ExtIdleNotifierV1>,
    idlers: Heard<dyn Fn(bool)>,
    pub toplevels: Toplevels,
    pub workspaces: Spaces,
    pub captures: Captures,
    pub hyprland: Hyprland,
    pub lock: RefCell<Option<Rc<Lock>>>,
}

impl RunePlatform {
    /// Has `end` run on this platform, if it is still there, when the runtime drops what it gets.
    pub(super) fn hold(&self, end: impl Fn(&Self) + 'static) -> Hold {
        let me = self.me.clone();
        Box::new(Guard(move || {
            if let Some(p) = me.upgrade() {
                end(&p);
            }
        }))
    }
}

impl Desktop for RunePlatform {
    fn inhibit_idle(&self, window: &dyn Window) -> Option<Hold> {
        self.desk.idle.get(&*self.link()?, 1)?;
        let w = self.window(window.id())?;
        w.hold_awake(true);
        Some(self.hold(move |_| w.hold_awake(false)))
    }

    fn watch_idle(&self, after: Duration, respect: bool, heard: Rc<dyn Fn(bool)>) -> Option<Hold> {
        let (link, seat) = (self.link()?, self.seat()?);
        let notifier = self.desk.notifier.get(&link, 2)?;
        let ms = after.as_millis().try_into().unwrap_or(u32::MAX);
        let id = self.desk.idlers.add(heard);
        let wl = if respect || rune_wayland::Proxy::version(notifier) < 2 {
            notifier.get_idle_notification(ms, &seat.wl, &link.qh, id)
        } else {
            notifier.get_input_idle_notification(ms, &seat.wl, &link.qh, id)
        };
        Some(self.hold(move |p| {
            wl.destroy();
            p.desk.idlers.remove(id);
        }))
    }

    fn inhibit_shortcuts(&self, window: &dyn Window, heard: Rc<dyn Fn(bool)>) -> Option<Hold> {
        self.desk.shortcuts.get(&*self.link()?, 1)?;
        let w = self.window(window.id())?;
        if w.has_shortcuts() {
            let heard = heard.clone();
            self.later(Later::Call(Box::new(move || heard(true))));
        }
        let id = w.shortcuts.add(heard);
        w.inhibit();
        Some(self.hold(move |_| {
            w.shortcuts.remove(id);
            w.inhibit();
        }))
    }

    fn grab_focus(&self, heard: Rc<dyn Fn(bool)>) -> Option<Rc<dyn FocusGrab>> {
        self.hold_focus(heard)
    }

    fn watch_toplevels(&self, list: ToplevelList, heard: Rc<dyn Fn(ToplevelEvent)>) -> Option<Hold> {
        self.watch_list(list, heard)
    }

    fn ask_toplevel(&self, id: u64, what: ToplevelRequest<'_>) {
        self.ask_handle(id, what);
    }

    fn can_capture(&self, list: ToplevelList) -> bool {
        self.captures_from(list)
    }

    fn capture(
        &self,
        source: CaptureSource,
        pointer: bool,
        heard: Rc<dyn Fn(CaptureEvent)>,
    ) -> Option<Rc<dyn Capture>> {
        self.take_shots(source, pointer, heard)
    }

    fn watch_workspaces(&self, heard: Rc<dyn Fn(&Workspaces)>) -> Option<Hold> {
        self.watch_spaces(heard)
    }

    fn ask_workspace(&self, id: u64, what: WorkspaceRequest) {
        self.desk.workspaces.ask(id, what);
    }

    fn lock(&self, heard: Rc<dyn Fn(LockEvent)>) -> Result<Rc<dyn SessionLock>, String> {
        Ok(self.lock_session(heard)?)
    }
}

impl Dispatch<ExtIdleNotificationV1, u64> for State {
    fn event(
        state: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(heard) = state.platform.desk.idlers.get(*id) {
            heard(matches!(event, ext_idle_notification_v1::Event::Idled));
        }
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(w) = state.platform.alive(of) {
            w.set_shortcuts(matches!(event, zwp_keyboard_shortcuts_inhibitor_v1::Event::Active));
        }
    }
}

delegate_noop!(State: ignore ExtIdleNotifierV1);
delegate_noop!(State: ignore ZwpIdleInhibitManagerV1);
delegate_noop!(State: ignore ZwpIdleInhibitorV1);
delegate_noop!(State: ignore ZwpKeyboardShortcutsInhibitManagerV1);
