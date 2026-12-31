//! Windows services and message hooks for the desktop event loop.
use super::*;
use dux_scene::{DragSpec, FileDialogLink, TrayEvent};
use rune_window::platform::windows::MonitorHandleExtWindows;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
pub(super) mod clip;
pub(super) mod ffi;
pub(super) mod menu;
/// How often Windows' own loops are interrupted for the app, in milliseconds. It doesn't go below 10.
const TICK: u32 = 10;

pub(super) struct System {
    pub(super) clipboard: Rc<clip::Shared>,
    pub(super) selection: Rc<crate::headless::Memory>,
    clipboard_count: Cell<u32>,
    /// Whether the app looked dark when it last heard about it.
    dark: Cell<bool>,
    /// Presses outside of them.
    presses: RefCell<Option<ffi::Presses>>,
    /// While Windows runs a loop of its own, for a window that is moved or a menu.
    pub(super) ticks: RefCell<Option<ffi::Ticks>>,
    /// Set up with the first menu or tray icon.
    pub(super) helper: std::cell::OnceCell<Option<ffi::Helper>>,
    pub(super) trays: RefCell<Trays>,
    pub(super) dialogs: RefCell<HashMap<u64, Dialog>>,
    /// What dialogs tell, from threads of their own.
    pub(super) told: (Sender<(u64, ffi::Told)>, Receiver<(u64, ffi::Told)>),
}
#[derive(Default)]
pub(super) struct Trays {
    /// By the number Windows has for each.
    pub(super) all: BTreeMap<u16, (u64, Rc<menu::Tray>)>,
    pub(super) last: u16,
}

pub(super) struct Dialog {
    pub(super) done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>,
    pub(super) link: FileDialogLink,
    pub(super) closer: ffi::Closer,
}

impl Default for System {
    fn default() -> Self {
        Self {
            clipboard: Rc::new(clip::Shared),
            selection: Rc::default(),
            clipboard_count: Cell::new(ffi::clipboard_count()),
            dark: Cell::new(ffi::dark_mode() == Some(true)),
            presses: RefCell::default(),
            ticks: RefCell::default(),
            helper: Default::default(),
            trays: RefCell::default(),
            dialogs: RefCell::default(),
            told: channel(),
        }
    }
}
impl RunePlatform {
    pub(super) fn look_changed(&self) {
        let now = ffi::dark_mode() == Some(true);
        if self.system.dark.replace(now) != now {
            self.later(Later::App(AppEvent::ColorSchemeChanged));
        }
    }

    pub(super) fn clipboard_changed(&self) {
        let count = ffi::clipboard_count();
        if self.system.clipboard_count.replace(count) != count {
            self.later(Later::App(AppEvent::ClipboardChanged));
        }
    }

    /// Windows runs a loop of its own from here on, or no longer does.
    pub(super) fn held_up(&self, now: bool) {
        // The one before goes first: there can be only one.
        drop(self.system.ticks.take());
        if now {
            let wake = self.wake.clone();
            *self.system.ticks.borrow_mut() = ffi::Ticks::new(TICK, move || wake.wake());
        }
    }

    pub(super) fn helper(&self) -> Option<&ffi::Helper> {
        let make = || {
            let me = self.me.clone();
            ffi::Helper::new(move |heard| {
                if let Some(p) = me.upgrade() {
                    p.heard(heard);
                }
            })
        };
        self.system.helper.get_or_init(make).as_ref()
    }

    pub(super) fn heard(&self, what: ffi::Heard) {
        let (number, message, at) = match what {
            ffi::Heard::Tray { number, message, at } => (number, message, at),
            ffi::Heard::TaskbarMade => {
                for (_, tray) in self.system.trays.borrow().all.values() {
                    tray.show();
                }
                return;
            }
        };
        let Some((id, tray)) = ({ self.system.trays.borrow().all.get(&number).cloned() }) else { return };
        let Some(event) = tray.event(message) else { return };
        let tell = |event| self.later(Later::App(AppEvent::Tray { id, event }));
        tell(event);
        // Of its own, as the icon may get another while it shows.
        let items = tray.menu.borrow().clone();
        if event == TrayEvent::MenuRequested && !items.is_empty() {
            tell(TrayEvent::MenuShown);
            let item = self.choose(&items, None, at);
            tell(TrayEvent::MenuHidden);
            if item.is_some() {
                self.later(Later::App(AppEvent::Menu { id, item }));
            }
        }
    }

    /// Shows a menu. Only for calls from the loop itself: what it delivers meanwhile has to be handled, not queued.
    pub(super) fn choose(&self, items: &[MenuItem], owner: Option<isize>, at: (i32, i32)) -> Option<u64> {
        let helper = self.helper()?;
        self.held_up(true);
        let chosen = menu::choose(items, owner, helper, at);
        self.held_up(false);
        chosen
    }

    /// Runs the drag from the loop, as it only ends with the button.
    pub(super) fn drag(&self, from: &Rc<Win>, drag: DragSpec) -> bool {
        let Some(helper) = self.helper() else { return false };
        let (me, from) = (self.me.clone(), from.clone());
        helper.soon(move || {
            let Some(p) = me.upgrade() else { return };
            let k = from.scale();
            let picture = drag.image.as_ref().map(|i| ffi::Picture {
                size: (i.width as i32, i.height as i32),
                bgra: i.rgba.as_chunks().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect(),
                spot: ((drag.hot_spot.x * k).round() as i32, (drag.hot_spot.y * k).round() as i32),
            });
            p.held_up(true);
            let action = ffi::drag(clip::items(drag.data), picture, drag.actions);
            p.held_up(false);
            from.later(WindowEvent::DragFinished(action.unwrap_or_else(|e| {
                p.complain(&format!("a drag out of a window: {e}"));
                0
            })));
        });
        true
    }

    pub(super) fn poll_system(&self) {
        while let Ok((id, what)) = self.system.told.1.try_recv() {
            match what {
                ffi::Told::Filter(n) => {
                    let link = self.system.dialogs.borrow().get(&id).map(|d| d.link.clone());
                    link.into_iter().for_each(|l| l.filter_picked(n));
                }
                ffi::Told::Files(files) => {
                    let dialog = self.system.dialogs.borrow_mut().remove(&id);
                    if let Some(d) = dialog {
                        d.link.closed();
                        (d.done)(files);
                    }
                }
            }
        }
    }
    pub(super) fn watch_presses(&self) {
        let mut presses = self.system.presses.borrow_mut();
        if presses.is_none() {
            let me = self.me.clone();
            *presses = ffi::Presses::new(move || {
                if let Some(p) = me.upgrade() {
                    p.dismiss(None);
                }
            });
        }
    }
    pub(super) fn stop_watching(&self) {
        self.system.presses.take();
    }
    pub(super) fn finish(&self) {
        self.system.ticks.take();
        self.system.trays.take();
        self.system.dialogs.take().into_values().for_each(|d| d.closer.close());
        self.system.presses.take();
    }
}
/// A number that stays the same while the monitor is there, and when it comes back.
pub(super) fn screen_id(m: &MonitorHandle) -> u64 {
    // FNV-1a of a name such as `\\.\DISPLAY1`.
    m.native_id().bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

pub(super) fn available(m: &MonitorHandle) -> Rect {
    ffi::work_area(m.hmonitor()).unwrap_or_else(|| geometry(m))
}

pub(super) fn screen(m: &MonitorHandle) -> Screen {
    let (units, whole, name) = (Units::of(m), geometry(m), m.native_id());
    let (w, h) = ffi::millimeters(&name).unwrap_or_default();
    Screen {
        id: screen_id(m),
        manufacturer: String::new(),
        model: String::new(),
        serial: String::new(),
        geometry: units.rect(whole),
        available: units.rect(available(m)),
        scale: units.scale,
        physical_mm: Size::new(w, h),
        refresh_hz: m.refresh_rate_millihertz().map_or(60.0, |r| f64::from(r) / 1000.0),
        // `Qt.LandscapeOrientation` or `Qt.PortraitOrientation`.
        orientation: if whole.w >= whole.h { 2 } else { 1 },
        name,
    }
}
