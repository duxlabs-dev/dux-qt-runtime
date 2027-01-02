//! X11 services for ordinary application windows.
mod drops;
use super::*;
pub(super) use drops::{Drops, Local};
use rune_transfer::clipboard::{self, ClipboardOffer, native::PrimaryBoard};
use rune_window::platform::x11::MonitorHandleExtX11;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Default)]
pub(super) struct System {
    pub(super) app_id: RefCell<String>,
    pub(super) active: Cell<Option<u64>>,
    pub(super) inside: Cell<Option<WindowId>>,
    monitors: RefCell<Vec<MonitorHandle>>,
    pub(super) modifiers: Cell<Modifiers>,
    pub(super) sentinel: crate::atspi::Sentinel,
    services: crate::services::Services,
    primary: Rc<Selection>,
    changed: Arc<AtomicBool>,
    watch: RefCell<Option<clipboard::ClipboardSubscription>>,
}

impl Linux for RunePlatform {
    fn services(&self) -> &crate::services::Services {
        &self.system.services
    }
    fn app_event(&self, e: AppEvent) {
        self.later(Later::App(e))
    }
    fn call(&self, f: Box<dyn FnOnce()>) {
        self.later(Later::Call(f))
    }
    fn warn(&self, what: &str) {
        self.complain(what)
    }
    fn dialog_parent(&self, _id: u64, parent: Option<u64>) -> (String, Option<crate::services::ZxdgExportedV2>) {
        let xid = parent.or(self.system.active.get()).and_then(|id| self.window(id)).and_then(|w| w.xid());
        (xid.map(|id| format!("x11:{id:x}")).unwrap_or_default(), None)
    }
}
impl RunePlatform {
    pub(super) fn board(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        match kind {
            ClipboardKind::Clipboard => {
                self.system.watch.borrow_mut().get_or_insert_with(|| {
                    let changed = self.system.changed.clone();
                    let wake = self.waker();
                    clipboard::on_changed(move || {
                        changed.store(true, Ordering::Release);
                        wake()
                    })
                });
                Rc::new(Board(self.system.changed.clone()))
            }
            ClipboardKind::Selection => self.system.primary.clone(),
        }
    }
    pub(super) fn finish(&self) {
        self.system.watch.take();
        self.system.primary.0.take();
        clipboard::shutdown();
    }

    pub(super) fn focus(&self, id: u64, on: bool) {
        if on {
            self.system.active.set(Some(id));
            // A Wayland compositor without data-control only reports clipboard changes on focus.
            if clipboard::watch::is_wayland_focused_active() {
                self.app_event(AppEvent::ClipboardChanged);
            }
        } else if self.system.active.get() == Some(id) {
            self.system.active.set(None);
            self.system.modifiers.set(Modifiers::NONE)
        }
    }
    pub(super) fn watch_presses(&self) {
        self.with_loop(|l| l.listen_device_events(rune_window::event::DeviceEvents::Always));
    }

    pub(super) fn stop_watching(&self) {
        self.with_loop(|l| l.listen_device_events(rune_window::event::DeviceEvents::Never));
    }

    pub(super) fn hear_windows(&self, l: &ActiveEventLoop) -> bool {
        // Rune invalidates its cache on RandR events without a window event.
        let mut monitors = self.system.monitors.borrow_mut();
        let key = |m: &MonitorHandle| (screen_id(m), geometry(m), m.scale_factor(), m.refresh_rate_millihertz());
        if !l.available_monitors().map(|m| key(&m)).eq(monitors.iter().map(key)) {
            let changed = !monitors.is_empty();
            *monitors = l.available_monitors().collect();
            if changed {
                self.app_event(AppEvent::ScreensChanged);
            }
        }
        drop(monitors);
        let on = self.system.sentinel.is_on();
        let access = self.system.sentinel.given.replace(on) || on;
        let windows: smallvec::SmallVec<[Rc<Win>; 4]> = self.windows.borrow().values().cloned().collect();
        let mut busy = false;
        for w in windows {
            if access {
                w.hear_access(self, on);
            }
            busy |= w.hear_x11();
        }
        busy
    }
    pub(super) fn poll_system(&self) {
        self.hear_services();
        if self.system.changed.swap(false, Ordering::Acquire) {
            self.app_event(AppEvent::ClipboardChanged)
        }
    }
}

fn offer(items: Vec<(String, Vec<u8>)>) -> ClipboardOffer {
    if items.is_empty() {
        return ClipboardOffer::new().text("");
    }
    items.into_iter().fold(ClipboardOffer::new(), |o, (mime, bytes)| {
        if mime == "text/plain" { o.text(String::from_utf8_lossy(&bytes).into_owned()) } else { o.mime(mime, bytes) }
    })
}

/// Rune sets this when it changes, until the app is told.
struct Board(Arc<AtomicBool>);
impl Clipboard for Board {
    fn is_news(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    fn formats(&self) -> Vec<String> {
        clipboard::clipboard_available_formats()
    }
    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        clipboard::clipboard_read_format(mime)
    }
    fn read(&self, mime: &str, most: usize, _: Duration, done: dux_scene::ClipboardRead) -> dux_scene::Hold {
        // Rune has a time limit of its own.
        let mime = mime.to_owned();
        let work = move || done(clipboard::clipboard_read_format(&mime).filter(|data| data.len() <= most));
        if let Err(e) = std::thread::Builder::new().name("paste".into()).stack_size(256 << 10).spawn(work) {
            eprintln!("dux-rune: clipboard: {e}")
        }
        Box::new(())
    }
    fn set(&self, items: Vec<(String, Vec<u8>)>) {
        if let Err(e) = clipboard::clipboard_write_formats(offer(items)) {
            eprintln!("dux-rune: clipboard: {e:?}")
        }
    }
}

#[derive(Default)]
struct Selection(RefCell<Option<PrimaryBoard>>);
impl Clipboard for Selection {
    fn formats(&self) -> Vec<String> {
        if self.data("text/plain").is_some() { vec!["text/plain".into()] } else { Vec::new() }
    }
    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        clipboard::clipboard_read_primary_format(mime)
    }
    fn set(&self, items: Vec<(String, Vec<u8>)>) {
        if items.is_empty() {
            self.0.take();
            return;
        }
        let mut board = self.0.borrow_mut();
        if board.as_ref().is_none_or(|b| !b.is_alive()) {
            *board = PrimaryBoard::open();
        }
        if let Some(board) = board.as_mut() {
            board.write_offer(&offer(items))
        }
    }
}
/// Rune's active flag only requests focus on map. For a new non-focusable toplevel,
/// ICCCM requires the InputHint flag with input set to False before the WM sees it.
pub(super) fn no_focus(xid: u32) -> Result<(), Box<dyn std::error::Error>> {
    use rune_x11::xproto::{AtomEnum, PropMode};
    let hints = AtomEnum::WM_HINTS;
    let (conn, _) = rune_x11::connect(None)?;
    conn.change_property32(PropMode::REPLACE, xid, hints, hints, &[1, 0, 0, 0, 0, 0, 0, 0, 0])?.check()?;
    Ok(())
}

pub(super) fn screen_id(m: &MonitorHandle) -> u64 {
    m.native_id().into()
}
/// EWMH gives one work area per virtual desktop, in root coordinates.
pub(super) fn available(m: &MonitorHandle) -> Rect {
    let whole = geometry(m);
    let Some((areas, current)) = rune_window::platform::x11::x11_work_area_raw() else { return whole };
    let Some(r) = areas.as_chunks::<4>().0.get(current.unwrap_or_default() as usize) else { return whole };
    let area = whole.intersect(Rect::new(r[0] as i32 as f64, r[1] as i32 as f64, r[2].into(), r[3].into()));
    if area.w > 0. && area.h > 0. { area } else { whole }
}

pub(super) fn screen(m: &MonitorHandle) -> Screen {
    let units = Units::of(m);
    let geometry = units.rect(geometry(m));
    Screen {
        id: screen_id(m),
        name: m.name().unwrap_or_default(),
        manufacturer: String::new(),
        model: String::new(),
        serial: String::new(),
        geometry,
        available: units.rect(available(m)),
        scale: units.scale,
        physical_mm: Size::default(),
        refresh_hz: m.refresh_rate_millihertz().map_or(60., |r| f64::from(r) / 1000.),
        orientation: if geometry.w >= geometry.h { 2 } else { 1 },
    }
}
