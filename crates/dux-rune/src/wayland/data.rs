//! What goes between programs: the clipboard, the primary selection, and drags.
//!
//! What this program offers it also answers itself. Asking the compositor for it would wait on a pipe for our own reply.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::os::fd::{AsFd, OwnedFd};
use std::rc::{Rc, Weak};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dux_scene::{
    AppEvent, Clipboard, ClipboardKind, ClipboardRead, DragSpec, DropEvent, Hold, InputEvent, Pixels, Point,
    TouchPhase, WindowEvent,
};
use rune_wayland::protocol::{
    wl_buffer::WlBuffer,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_seat::WlSeat,
    wl_shm::{self, WlShm},
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
};
use rune_wayland::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
    zwp_primary_selection_device_v1::{self, ZwpPrimarySelectionDeviceV1},
    zwp_primary_selection_offer_v1::{self, ZwpPrimarySelectionOfferV1},
    zwp_primary_selection_source_v1::{self, ZwpPrimarySelectionSourceV1},
};
use rune_wayland::wp::viewporter::client::wp_viewport::WpViewport;
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::RunePlatform;
use super::link::{Link, State};
use super::seat::Seat;
use super::units;
use super::window::{Of, WlWindow};

type Items = Vec<(String, Vec<u8>)>;

const PLAIN: &str = "text/plain";
// Qt Wayland requests the UTF-8 MIME type first. X11 targets such as
// UTF8_STRING are separate formats, even when a bridge offers both.
const UTF8: &str = "text/plain;charset=utf-8";
const TEXT: [&str; 2] = [PLAIN, UTF8];
/// Taken for plain text when it is all an old X11 program offers. Qt pastes nothing then.
const LEGACY: &str = "UTF8_STRING";
/// How long a program may take to go on with what it was asked for.
const PATIENCE: Duration = Duration::from_secs(1);

/// What an offer said of itself.
#[derive(Default)]
pub(crate) struct Offered(Mutex<Told>);

struct Told {
    mimes: Vec<String>,
    actions: DndAction,
    action: DndAction,
}

impl Default for Told {
    fn default() -> Self {
        Self { mimes: Vec::new(), actions: DndAction::None, action: DndAction::None }
    }
}

impl Offered {
    fn with<R>(&self, f: impl FnOnce(&mut Told) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

enum Offer {
    Data(WlDataOffer),
    Primary(ZwpPrimarySelectionOfferV1),
}

impl Offer {
    fn mimes(&self) -> Vec<String> {
        let told = match self {
            Self::Data(o) => o.data::<Offered>(),
            Self::Primary(o) => o.data::<Offered>(),
        };
        told.map(|t| t.with(|t| t.mimes.clone())).unwrap_or_default()
    }

    /// The read end of a pipe that the data will come through.
    fn ask(&self, mime: &str) -> Option<OwnedFd> {
        let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).ok()?;
        match self {
            Self::Data(o) => o.receive(mime.into(), write.as_fd()),
            Self::Primary(o) => o.receive(mime.into(), write.as_fd()),
        }
        Some(read)
    }

    fn read(&self, link: &Link, wanted: Vec<(String, String)>) -> Items {
        let pipes = wanted.into_iter().filter_map(|(name, asked)| Some((name, self.ask(&asked)?))).collect();
        _ = link.conn.flush();
        read_all(pipes)
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        match self {
            Self::Data(o) => o.destroy(),
            Self::Primary(o) => o.destroy(),
        }
    }
}

/// Reads all pipes at once to their ends. Those that stall are left out.
fn read_all(pipes: Vec<(String, OwnedFd)>) -> Items {
    let count = pipes.len();
    let mut open: Vec<(usize, String, OwnedFd, Vec<u8>)> =
        pipes.into_iter().enumerate().map(|(i, (name, fd))| (i, name, fd, Vec::new())).collect();
    let mut done: Vec<Option<(String, Vec<u8>)>> = vec![None; count];
    let mut until = Instant::now() + PATIENCE;
    let mut chunk = vec![0; 1 << 16];
    while !open.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let ready: Vec<bool> = {
            let mut fds: Vec<_> = open.iter().map(|p| PollFd::new(&p.2, PollFlags::IN)).collect();
            match poll(&mut fds, Timespec::try_from(left).ok().as_ref()) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => break,
                Ok(_) => fds.iter().map(|f| !f.revents().is_empty()).collect(),
            }
        };
        let mut ready = ready.into_iter();
        open.retain_mut(|(i, name, fd, data)| {
            if !ready.next().unwrap_or(false) {
                return true;
            }
            match rustix::io::read(&*fd, &mut chunk) {
                Ok(0) => {
                    done[*i] = Some((std::mem::take(name), std::mem::take(data)));
                    false
                }
                Ok(n) => {
                    data.extend_from_slice(&chunk[..n]);
                    until = Instant::now() + PATIENCE;
                    true
                }
                Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => true,
                Err(_) => false,
            }
        });
    }
    done.into_iter().flatten().collect()
}

/// Gives `done` what comes through `pipe` until its end, if that is at most `most` bytes and comes in time. Ends without a
/// word once the other end of `off` is closed.
fn read_apart(pipe: OwnedFd, off: OwnedFd, most: usize, within: Duration, done: ClipboardRead) {
    let until = Instant::now() + within;
    let read = move || {
        let mut data = Vec::new();
        let mut chunk = vec![0; 1 << 16];
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Some(None);
            }
            let mut fds = [PollFd::new(&pipe, PollFlags::IN), PollFd::new(&off, PollFlags::IN)];
            match poll(&mut fds, Timespec::try_from(left).ok().as_ref()) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(_) => return Some(None),
                Ok(_) => {}
            }
            if !fds[1].revents().is_empty() {
                return None;
            }
            if fds[0].revents().is_empty() {
                continue;
            }
            match rustix::io::read(&pipe, &mut chunk) {
                Ok(0) => return Some(Some(data)),
                Ok(n) if n > most - data.len() => return Some(None),
                Ok(n) => data.extend_from_slice(&chunk[..n]),
                Err(rustix::io::Errno::INTR | rustix::io::Errno::AGAIN) => {}
                Err(_) => return Some(None),
            }
        }
    };
    let work = move || {
        if let Some(data) = read() {
            done(data);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("paste".into()).stack_size(256 << 10).spawn(work) {
        eprintln!("dux-rune: clipboard: {e}");
    }
}

/// The names to show for what is offered: plain text once, under its plain name.
fn names(mimes: &[String]) -> Vec<String> {
    let mut names = Vec::new();
    let has_plain = mimes.iter().any(|m| TEXT.contains(&m.as_str()));
    for m in mimes {
        let is_plain = TEXT.contains(&m.as_str()) || (m == LEGACY && !has_plain);
        let name = if is_plain { PLAIN } else { m };
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// What to ask an offer for to get `mime`.
fn pick(mimes: &[String], mime: &str) -> Option<String> {
    let has = |m: &&str| mimes.iter().any(|o| o == m);
    if mime == PLAIN {
        return [UTF8, PLAIN, LEGACY].into_iter().find(has).map(String::from);
    }
    mimes.iter().find(|m| *m == mime).cloned()
}

/// What to offer for items: plain text goes under every name programs look for.
fn offers(items: &Items) -> Vec<String> {
    let mut all = Vec::new();
    for (mime, _) in items {
        let given: &[&str] = if mime == PLAIN { &TEXT } else { &[mime] };
        for m in given {
            if !all.iter().any(|a| a == m) {
                all.push((*m).to_string());
            }
        }
    }
    all
}

fn find<'a>(items: &'a Items, mime: &str) -> Option<&'a Vec<u8>> {
    let named = |name: &str| items.iter().find(|(m, _)| m == name).map(|(_, d)| d);
    named(mime).or_else(|| TEXT.contains(&mime).then(|| named(PLAIN)).flatten())
}

/// Writes off the main thread: the other side may read slowly, or never.
fn answer(items: Option<&Items>, mime: &str, fd: OwnedFd) {
    let Some(data) = items.and_then(|i| find(i, mime)).cloned() else { return };
    std::thread::spawn(move || {
        // It may stop reading at any time, which is its business.
        _ = std::fs::File::from(fd).write_all(&data);
    });
}

enum Source {
    Data(WlDataSource),
    Primary(ZwpPrimarySelectionSourceV1),
}

impl Drop for Source {
    fn drop(&mut self) {
        match self {
            Self::Data(s) => s.destroy(),
            Self::Primary(s) => s.destroy(),
        }
    }
}

/// The clipboard or the primary selection.
pub(crate) struct Selection {
    platform: Weak<RunePlatform>,
    kind: ClipboardKind,
    /// What this program copied last, until another one does.
    own: RefCell<Option<Items>>,
    source: RefCell<Option<Source>>,
    offer: RefCell<Option<Offer>>,
}

impl Selection {
    pub fn new(platform: Weak<RunePlatform>, kind: ClipboardKind) -> Rc<Self> {
        Rc::new(Self { platform, kind, own: RefCell::default(), source: RefCell::default(), offer: RefCell::default() })
    }

    /// Before the connection goes.
    pub fn close(&self) {
        self.source.take();
        self.offer.take();
    }

    fn changed(&self) {
        if self.kind == ClipboardKind::Clipboard
            && let Some(p) = self.platform.upgrade()
        {
            p.app_event(AppEvent::ClipboardChanged);
        }
    }

    fn offered(&self, offer: Option<Offer>) {
        *self.offer.borrow_mut() = offer;
        // Our own comes back to us as an offer too.
        if self.source.borrow().is_none() {
            self.own.take();
            self.changed();
        }
    }

    fn cancelled(&self) {
        self.source.take();
        self.own.take();
        self.changed();
    }

    /// Takes the selection for what this program has set, if the compositor may let it.
    fn claim(&self, items: &Items) -> Option<()> {
        let platform = self.platform.upgrade()?;
        let (link, seat) = platform.link().zip(platform.seat())?;
        let serial = seat.serial.get()?;
        let (d, qh) = (&seat.data, &link.qh);
        let source = match self.kind {
            ClipboardKind::Clipboard => {
                let source = link.data.as_ref()?.create_data_source(qh, ());
                offers(items).into_iter().for_each(|m| source.offer(m));
                d.wl.as_ref()?.set_selection(Some(&source), serial);
                Source::Data(source)
            }
            ClipboardKind::Selection => {
                let source = link.primary.as_ref()?.create_source(qh, ());
                offers(items).into_iter().for_each(|m| source.offer(m));
                d.primary.as_ref()?.set_selection(Some(&source), serial);
                Source::Primary(source)
            }
        };
        self.source.replace(Some(source));
        Some(())
    }
}

impl Clipboard for Selection {
    fn is_news(&self) -> bool {
        self.kind == ClipboardKind::Clipboard
            && self.platform.upgrade().is_some_and(|p| p.will_tell(&AppEvent::ClipboardChanged))
    }

    fn formats(&self) -> Vec<String> {
        if let Some(own) = &*self.own.borrow() {
            return own.iter().map(|(mime, _)| mime.clone()).collect();
        }
        self.offer.borrow().as_ref().map(|o| names(&o.mimes())).unwrap_or_default()
    }

    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        if let Some(own) = &*self.own.borrow() {
            return find(own, mime).cloned();
        }
        let link = self.platform.upgrade()?.link()?;
        let offer = self.offer.borrow();
        let offer = offer.as_ref()?;
        let asked = pick(&offer.mimes(), mime)?;
        offer.read(&link, vec![(mime.into(), asked)]).pop().map(|(_, data)| data)
    }

    fn read(&self, mime: &str, most: usize, within: Duration, done: ClipboardRead) -> Hold {
        let own = self.own.borrow().as_ref().map(|own| find(own, mime).filter(|d| d.len() <= most).cloned());
        if let Some(data) = own {
            done(data);
            return Box::new(());
        }
        let ask = || {
            let link = self.platform.upgrade()?.link()?;
            let offer = self.offer.borrow();
            let offer = offer.as_ref()?;
            let (off, hold) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).ok()?;
            let pipe = offer.ask(&pick(&offer.mimes(), mime)?)?;
            _ = link.conn.flush();
            Some((pipe, off, hold))
        };
        let Some((pipe, off, hold)) = ask() else {
            done(None);
            return Box::new(());
        };
        read_apart(pipe, off, most, within, done);
        Box::new(hold)
    }

    fn set(&self, items: Items) {
        if self.claim(&items).is_none() {
            self.source.take();
        }
        *self.own.borrow_mut() = Some(items);
        self.changed();
    }
}

/// A drag over one of our windows.
struct Over {
    of: Of,
    offer: Option<Offer>,
    serial: u32,
    at: Point,
    taken: bool,
    /// The `Qt.DropAction` the window would take it with.
    action: u32,
}

/// A drag that started here.
struct Dragged {
    window: Weak<WlWindow>,
    items: Items,
    source: Source,
    actions: u32,
    action: Cell<u32>,
    /// Those that were down, and where. The window hears nothing more of them until the end.
    fingers: Vec<(i32, Point)>,
    _icon: Option<Icon>,
}

struct Icon {
    surface: WlSurface,
    viewport: Option<WpViewport>,
    buffer: WlBuffer,
}

impl Drop for Icon {
    fn drop(&mut self) {
        if let Some(v) = &self.viewport {
            v.destroy();
        }
        self.surface.destroy();
        self.buffer.destroy();
    }
}

pub(crate) struct Device {
    wl: Option<WlDataDevice>,
    primary: Option<ZwpPrimarySelectionDeviceV1>,
    over: RefCell<Option<Over>>,
    dragged: RefCell<Option<Dragged>>,
}

impl Device {
    pub fn new(link: &Link, seat: &WlSeat) -> Self {
        Self {
            wl: link.data.as_ref().map(|m| m.get_data_device(seat, &link.qh, ())),
            primary: link.primary.as_ref().map(|m| m.get_device(seat, &link.qh, ())),
            over: RefCell::default(),
            dragged: RefCell::default(),
        }
    }

    pub fn release(&self) {
        self.over.take();
        self.finish(0);
        if let Some(d) = self.wl.as_ref().filter(|d| d.version() >= 2) {
            d.release();
        }
        if let Some(d) = &self.primary {
            d.destroy();
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.dragged.borrow().is_some()
    }

    /// Whether the compositor could be asked to take the drag over.
    pub fn start(&self, seat: &Seat, link: &Link, w: &Rc<WlWindow>, drag: DragSpec) -> bool {
        let Some(((manager, device), serial)) = link.data.as_ref().zip(self.wl.as_ref()).zip(seat.press.get()) else {
            return false;
        };
        let held = seat.pointer.holds_button() || seat.has_finger_on(w);
        let Some(origin) = w.surface().filter(|_| held) else { return false };
        let source = manager.create_data_source(&link.qh, ());
        offers(&drag.data).into_iter().for_each(|m| source.offer(m));
        if source.version() >= 3 {
            source.set_actions(to_wayland(drag.actions));
        }
        let icon = drag.image.as_ref().and_then(|i| icon(link, i, drag.hot_spot, w.density()));
        device.start_drag(Some(&source), &origin, icon.as_ref().map(|i| &i.surface), serial);
        // Attached only now, when the surface has its role.
        if let Some(i) = &icon {
            i.surface.commit();
        }
        seat.pointer.give_up_buttons();
        let source = Source::Data(source);
        let items = drag.data;
        self.dragged.replace(Some(Dragged {
            window: Rc::downgrade(w),
            items,
            source,
            actions: drag.actions,
            action: Cell::new(0),
            fingers: seat.give_up_fingers(w),
            _icon: icon,
        }));
        true
    }

    fn finish(&self, action: u32) {
        let Some(d) = self.dragged.take() else { return };
        if let Some(w) = d.window.upgrade() {
            if !d.fingers.is_empty() {
                for (id, pos) in d.fingers {
                    let (id, phase) = (id as u64, TouchPhase::Cancel);
                    w.handler.input(InputEvent::Touch { id, phase, pos, pressure: 0.0, time_ms: 0 });
                }
                w.handler.input(InputEvent::TouchFrame);
            }
            // Older versions of sway leave the drag's picture where nothing else changes.
            w.show_anew();
            w.later(WindowEvent::DragFinished(action));
        }
    }

    fn is_dragged(&self, source: &WlDataSource) -> bool {
        self.dragged.borrow().as_ref().is_some_and(|d| matches!(&d.source, Source::Data(s) if s == source))
    }

    /// Tells the window of the drag, and the source whether it would be taken.
    fn hover(&self, platform: &RunePlatform, entered: bool) {
        let Some((of, at)) = self.over.borrow().as_ref().map(|o| (o.of, o.at)) else { return };
        let Some(w) = platform.alive(&of) else { return };
        let o = w.origin();
        let pos = Point::new(at.x - o.x, at.y - o.y);
        let told = self.over.borrow().as_ref().and_then(|o| {
            let Some(Offer::Data(d)) = &o.offer else { return None };
            Some(d.data::<Offered>()?.with(|t| (t.mimes.clone(), from_wayland(t.actions))))
        });
        let (mimes, told) = told.unwrap_or_default();
        // Of our own the window also learns what Wayland has no word for.
        let actions = self.dragged.borrow().as_ref().map_or(told, |d| d.actions);
        let event = if entered {
            DropEvent::Enter { pos, formats: names(&mimes), actions }
        } else {
            DropEvent::Move { pos, actions }
        };
        let takes = w.handler.input(InputEvent::Drop(event));
        let mut over = self.over.borrow_mut();
        let Some(over) = &mut *over else { return };
        let action = w.handler.drop_action();
        if (over.taken, over.action) == (takes, action) && !entered {
            return;
        }
        (over.taken, over.action) = (takes, action);
        let Some(Offer::Data(d)) = &over.offer else { return };
        d.accept(over.serial, takes.then(|| mimes.first().cloned()).flatten());
        if d.version() >= 3 {
            let wanted = if takes { to_wayland(actions) } else { DndAction::None };
            let first = to_wayland(action);
            d.set_actions(wanted, preferred(if wanted.contains(first) { first } else { wanted }));
        }
    }

    fn dropped(&self, platform: &RunePlatform, link: &Link) {
        let Some(over) = self.over.take() else { return };
        let (Some(w), Some(offer)) = (platform.alive(&over.of), &over.offer) else { return };
        let Offer::Data(d) = offer else { return };
        let chosen = d.data::<Offered>().map_or(DndAction::None, |o| o.with(|t| t.action));
        if !over.taken || d.version() >= 3 && chosen == DndAction::None {
            w.handler.input(InputEvent::Drop(DropEvent::Leave));
            return;
        }
        let data = match &*self.dragged.borrow() {
            Some(d) => d.items.clone(),
            None => {
                let mimes = offer.mimes();
                let wanted = names(&mimes).into_iter().filter_map(|n| pick(&mimes, &n).map(|m| (n, m)));
                offer.read(link, wanted.collect())
            }
        };
        let o = w.origin();
        let pos = Point::new(over.at.x - o.x, over.at.y - o.y);
        let action = if d.version() >= 3 { from_wayland(chosen) } else { COPY };
        let used = w.handler.input(InputEvent::Drop(DropEvent::Drop { pos, data, action }));
        if used && d.version() >= 3 {
            d.finish();
        }
        if used && self.is_dragging() {
            self.finish(w.handler.drop_action());
        }
    }
}

/// `Qt.DropAction`.
const COPY: u32 = 1;
const MOVE: u32 = 2;

fn from_wayland(a: DndAction) -> u32 {
    let one = |wl, qt| if a.contains(wl) { qt } else { 0 };
    one(DndAction::Copy, COPY) | one(DndAction::Move, MOVE)
}

/// Wayland has no links. What could only be linked is copied.
fn to_wayland(actions: u32) -> DndAction {
    let mut all = DndAction::None;
    if actions & MOVE != 0 {
        all |= DndAction::Move;
    }
    if actions & COPY != 0 || all == DndAction::None {
        all |= DndAction::Copy;
    }
    all
}

fn preferred(of: DndAction) -> DndAction {
    [DndAction::Copy, DndAction::Move].into_iter().find(|a| of.contains(*a)).unwrap_or(DndAction::None)
}

/// The picture under the pointer during a drag.
fn icon(link: &Link, image: &Pixels, hot_spot: Point, scale: f64) -> Option<Icon> {
    let (w, h) = (image.width, image.height);
    if w == 0 || h == 0 {
        return None;
    }
    let shm = link.shm.as_ref()?;
    // The format is little-endian ARGB.
    let bytes: Vec<u8> = image.rgba.as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect();
    let mut file = std::fs::File::from(rustix::fs::memfd_create("dux-drag", rustix::fs::MemfdFlags::CLOEXEC).ok()?);
    file.write_all(&bytes).ok()?;
    let pool = shm.create_pool(file.as_fd(), bytes.len() as i32, &link.qh, ());
    let buffer = pool.create_buffer(0, w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888, &link.qh, ());
    pool.destroy();
    let surface = link.compositor.create_surface(&link.qh, ());
    let from = |v: f64| -(v * units::zoom()).round() as i32;
    let (dx, dy) = (from(hot_spot.x), from(hot_spot.y));
    if surface.version() >= 5 {
        surface.attach(Some(&buffer), 0, 0);
        surface.offset(dx, dy);
    } else {
        surface.attach(Some(&buffer), dx, dy);
    }
    let viewport = link.viewporter.as_ref().map(|v| v.get_viewport(&surface, &link.qh, ()));
    if let Some(v) = &viewport {
        let side = |n: u32| (f64::from(n) / scale).round().max(1.0) as i32;
        v.set_destination(side(w), side(h));
    }
    surface.damage_buffer(0, 0, w as i32, h as i32);
    Some(Icon { surface, viewport, buffer })
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event as E;
        let platform = &state.platform;
        let Some((seat, link)) = platform.seat().zip(platform.link()) else { return };
        let d = &seat.data;
        match event {
            E::Enter { serial, surface, x, y, id } => {
                let offer = id.map(Offer::Data);
                let Some(of) = Of::surface(&surface) else { return };
                d.over.replace(Some(Over { of, offer, serial, at: units::place(x, y), taken: false, action: 0 }));
                d.hover(platform, true);
            }
            E::Motion { x, y, .. } => {
                if let Some(o) = &mut *d.over.borrow_mut() {
                    o.at = units::place(x, y);
                }
                d.hover(platform, false);
            }
            E::Leave => {
                if let Some(w) = d.over.take().and_then(|o| platform.alive(&o.of)) {
                    w.handler.input(InputEvent::Drop(DropEvent::Leave));
                }
            }
            E::Drop => d.dropped(platform, &link),
            E::Selection { id } => platform.selection(ClipboardKind::Clipboard).offered(id.map(Offer::Data)),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offered::default()),
    ]);
}

impl Dispatch<WlDataOffer, Offered> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        told: &Offered,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_offer::Event as E;
        told.with(|t| match event {
            E::Offer { mime_type } => t.mimes.push(mime_type),
            E::SourceActions { source_actions: WEnum::Value(a) } => t.actions = a,
            E::Action { dnd_action: WEnum::Value(a) } => t.action = a,
            _ => {}
        });
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_source::Event as E;
        let platform = &state.platform;
        let Some(seat) = platform.seat() else { return };
        let d = &seat.data;
        if d.is_dragged(source) {
            match event {
                E::Send { mime_type, fd } => {
                    answer(d.dragged.borrow().as_ref().map(|d| &d.items), &mime_type, fd);
                }
                E::Action { dnd_action: WEnum::Value(a) } => {
                    if let Some(d) = &*d.dragged.borrow() {
                        d.action.set(from_wayland(a));
                    }
                }
                E::DndFinished => {
                    let action = d.dragged.borrow().as_ref().map_or(0, |d| d.action.get());
                    d.finish(action);
                }
                E::Cancelled => d.finish(0),
                _ => {}
            }
            return;
        }
        let selection = platform.selection(ClipboardKind::Clipboard);
        if !matches!(&*selection.source.borrow(), Some(Source::Data(s)) if s == source) {
            return;
        }
        match event {
            E::Send { mime_type, fd } => answer(selection.own.borrow().as_ref(), &mime_type, fd),
            E::Cancelled => selection.cancelled(),
            _ => {}
        }
    }
}

impl Dispatch<ZwpPrimarySelectionDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpPrimarySelectionDeviceV1,
        event: zwp_primary_selection_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_primary_selection_device_v1::Event::Selection { id } = event {
            state.platform.selection(ClipboardKind::Selection).offered(id.map(Offer::Primary));
        }
    }

    event_created_child!(State, ZwpPrimarySelectionDeviceV1, [
        zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (ZwpPrimarySelectionOfferV1, Offered::default()),
    ]);
}

impl Dispatch<ZwpPrimarySelectionOfferV1, Offered> for State {
    fn event(
        _: &mut Self,
        _: &ZwpPrimarySelectionOfferV1,
        event: zwp_primary_selection_offer_v1::Event,
        told: &Offered,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_primary_selection_offer_v1::Event::Offer { mime_type } = event {
            told.with(|t| t.mimes.push(mime_type));
        }
    }
}

impl Dispatch<ZwpPrimarySelectionSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        source: &ZwpPrimarySelectionSourceV1,
        event: zwp_primary_selection_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_primary_selection_source_v1::Event as E;
        let selection = state.platform.selection(ClipboardKind::Selection);
        if !matches!(&*selection.source.borrow(), Some(Source::Primary(s)) if s == source) {
            return;
        }
        match event {
            E::Send { mime_type, fd } => answer(selection.own.borrow().as_ref(), &mime_type, fd),
            E::Cancelled => selection.cancelled(),
            _ => {}
        }
    }
}

delegate_noop!(State: ignore WlDataDeviceManager);
delegate_noop!(State: ignore ZwpPrimarySelectionDeviceManagerV1);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: ignore WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlSurface);

#[cfg(test)]
mod tests {
    use super::*;

    fn pipe() -> (OwnedFd, OwnedFd) {
        rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).unwrap()
    }

    #[test]
    fn pipes_are_read_together_and_stalled_ones_dropped() {
        let ((a, to_a), (b, to_b), (c, _never)) = (pipe(), pipe(), pipe());
        let big = vec![7; 300_000];
        let items = vec![("a".to_string(), big.clone()), ("b".to_string(), b"small".to_vec())];
        answer(Some(&items), "a", to_a);
        answer(Some(&items), "b", to_b);
        let got = read_all(vec![("a".into(), a), ("c".into(), c), ("b".into(), b)]);
        assert_eq!(got, items);
    }

    #[test]
    fn a_partial_offer_that_stalls_is_not_a_completed_drop() {
        let ((empty, eof), (partial, writer), (other, ready)) = (pipe(), pipe(), pipe());
        drop(eof);
        // Keep this write end open after a prefix, as a stopped source would.
        rustix::io::write(&writer, b"half").unwrap();
        rustix::io::write(&ready, b"available").unwrap();
        drop(ready);
        let got = read_all(vec![(PLAIN.into(), empty), ("text/html".into(), partial), ("other".into(), other)]);
        assert_eq!(got, [(PLAIN.to_string(), vec![]), ("other".to_string(), b"available".to_vec())]);
        assert!(read_all(Vec::new()).is_empty());
    }

    #[test]
    fn a_hundred_megabytes_of_text() {
        // Both external drops and clipboard reads use this pipe reader.
        let (input, output) = pipe();
        let writer = std::thread::spawn(move || {
            let mut file = std::fs::File::from(output);
            let block = vec![b'x'; 1 << 20];
            for _ in 0..100 {
                file.write_all(&block).unwrap();
            }
        });
        let mut got = read_all(vec![(PLAIN.into(), input)]);
        writer.join().unwrap();
        let (name, data) = got.pop().unwrap();
        assert_eq!(name, PLAIN);
        assert_eq!(data.len(), 100 << 20);
        assert!(data.iter().all(|c| *c == b'x'));
    }

    #[test]
    fn wayland_plain_text_prefers_mime_types() {
        let offered = ["UTF8_STRING".into(), PLAIN.into()];
        assert_eq!(pick(&offered, PLAIN).as_deref(), Some(PLAIN));
        let items = vec![(PLAIN.to_string(), b"x".to_vec())];
        assert_eq!(offers(&items), [PLAIN, "text/plain;charset=utf-8"]);
    }

    #[test]
    fn plain_text_aliases_do_not_hide_explicit_formats() {
        let items = vec![(PLAIN.to_string(), b"x".to_vec()), ("text/html".to_string(), b"<b>".to_vec())];
        let offered = offers(&items);
        assert_eq!(offered.len(), 3);
        assert_eq!(names(&offered), ["text/plain", "text/html"]);
        assert_eq!(find(&items, UTF8).unwrap(), b"x");
        assert!(find(&items, "image/png").is_none());
        assert_eq!(pick(&offered, PLAIN).as_deref(), Some(UTF8));
        let legacy = ["STRING".into(), "UTF8_STRING".into()];
        assert_eq!(names(&legacy), ["STRING", PLAIN]);
        assert_eq!(pick(&legacy, PLAIN).as_deref(), Some("UTF8_STRING"));
        assert_eq!(names(&["UTF8_STRING".into(), PLAIN.into()]), ["UTF8_STRING", PLAIN]);
    }

    #[test]
    fn links_are_copied() {
        assert_eq!(to_wayland(4), DndAction::Copy);
        assert_eq!(to_wayland(3), DndAction::Copy | DndAction::Move);
        assert_eq!(from_wayland(DndAction::Copy | DndAction::Move), 3);
        assert_eq!(preferred(DndAction::Move), DndAction::Move);
    }
}
