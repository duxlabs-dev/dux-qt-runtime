//! Linux: windows, input and the desktop, on Wayland.
//!
//! One loop reads the compositor's events and hands them on. The runtime's calls send requests and change state, and
//! what they cause goes through [`RunePlatform::later`], so that the runtime is never called from inside a call it made.

use crate::atspi;
mod activation;
mod blur;
mod capture;
mod client;
mod data;
mod desktop;
pub(crate) mod export;
mod ffi;
mod frame;
mod hyprland;
mod keyboard;
mod keys;
mod leaving;
mod link;
mod lock;
mod pace;
mod protocols;
mod role;
mod screens;
mod seat;
use crate::services::{self, Linux};
mod slow;
mod text_input;
mod toplevels;
mod units;
mod unused;
mod video;
mod wake;
mod window;
mod workspaces;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use dux_scene::{
    App, AppEvent, ApplicationState, Clipboard, ClipboardKind, FileDialog, Frame, MenuItem, MenuPlace, Pixels,
    Platform, Point, Screen, ShaderMaker, TextEngine, TrayIcon, Waker, Window, WindowEvent, WindowHandler, WindowSpec,
};
use rune_wayland::protocol::{wl_output::WlOutput, wl_registry::WlRegistry};
use rune_wayland::{EventQueue, WaylandError};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::offscreen::Offscreen;
use crate::render::ExternalFrame;
use crate::render::memory::Memory;
use data::Selection;
use desktop::Desk;
use link::{Link, State};
use pace::Pace;
use screens::Output;
use seat::Seat;
use wake::Wake;
use window::{Of, WlWindow};

enum Later {
    App(AppEvent),
    Window(Rc<WlWindow>, WindowEvent),
    Call(Box<dyn FnOnce()>),
}

pub struct RunePlatform {
    me: Weak<Self>,
    draw: Offscreen,
    wake: Arc<Wake>,
    app_id: RefCell<String>,
    /// While the loop runs.
    link: RefCell<Option<Rc<Link>>>,
    outputs: RefCell<Vec<Output>>,
    seat: RefCell<Option<Rc<Seat>>>,
    /// By their number. A list of its own for each that comes or goes, as every turn goes through it many times.
    windows: RefCell<Rc<[Rc<WlWindow>]>>,
    pace: Pace,
    next_id: Cell<u64>,
    /// How many there were, on all seats.
    presses: Cell<u64>,
    later: RefCell<VecDeque<Later>>,
    watched: dux_scene::Watched,
    exit: Cell<Option<i32>>,
    clipboards: [Rc<Selection>; 2],
    desk: Desk,
    clients: client::Clients,
    tokens: activation::Tokens,
    services: services::Services,
    connection: Cell<Option<rune_wayland::Connection>>,
    active: Cell<bool>,
    sentinel: atspi::Sentinel,
    /// The compositor has been sent the first complete frame.
    presented: Cell<bool>,
    /// What windows can be drawn into with, on the GPU there was after so many were lost.
    modes: RefCell<(u64, Arc<OnceLock<window::Modes>>)>,
    unused: unused::Unused,
    state_changed: Cell<bool>,
    poll_keyboard: Cell<bool>,
    map_keyboard: Cell<bool>,
    /// What was asked for and isn't there, said once each.
    said: RefCell<BTreeSet<String>>,
    /// Of the videos that no GPU decodes.
    videos: RefCell<Vec<std::sync::Weak<Memory>>>,
}

impl RunePlatform {
    /// The next grab of a locked session is the one its unlocking waits for.
    fn rest_drawing(&self) {
        if self.desk.lock.borrow().is_some() {
            return self.draw.rest_ready_to_grab();
        }
        self.draw.rest();
    }

    pub fn new() -> Rc<Self> {
        Self::with_connection(None)
    }
    pub(super) fn with_connection(connection: Option<rune_wayland::Connection>) -> Rc<Self> {
        let me = Rc::new_cyclic(|me| Self {
            me: me.clone(),
            draw: Offscreen::default(),
            wake: Arc::default(),
            app_id: RefCell::default(),
            link: RefCell::default(),
            outputs: RefCell::default(),
            seat: RefCell::default(),
            windows: RefCell::new(Rc::new([])),
            pace: Pace::default(),
            next_id: Cell::new(1),
            presses: Cell::new(0),
            later: RefCell::default(),
            watched: Default::default(),
            exit: Cell::new(None),
            clipboards: [ClipboardKind::Clipboard, ClipboardKind::Selection].map(|k| Selection::new(me.clone(), k)),
            desk: Desk::default(),
            clients: Default::default(),
            tokens: Default::default(),
            services: Default::default(),
            connection: Cell::new(connection),
            active: Cell::new(false),
            sentinel: Default::default(),
            presented: Cell::new(false),
            videos: RefCell::default(),
            said: RefCell::default(),
            modes: RefCell::default(),
            unused: Default::default(),
            state_changed: Cell::default(),
            poll_keyboard: Cell::default(),
            map_keyboard: Cell::default(),
        });
        // Start the portal threads before the driver can hold the loader lock.
        if !crate::small::is_small() {
            me.dark();
            me.draw.warm_up();
        }
        me
    }

    /// Sets, replaces or removes what `TextureSource::External(id)` draws. The windows that show it repaint.
    pub fn set_external(&self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.draw.set_external(id, frame)?;
        self.windows().iter().for_each(|w| w.external_changed(id));
        Ok(())
    }

    fn link(&self) -> Option<Rc<Link>> {
        self.link.borrow().clone()
    }

    fn window(&self, id: u64) -> Option<Rc<WlWindow>> {
        self.windows.borrow().iter().find(|w| w.id() == id).cloned()
    }

    fn windows(&self) -> Rc<[Rc<WlWindow>]> {
        self.windows.borrow().clone()
    }

    fn output(&self, screen: Option<u64>) -> Option<WlOutput> {
        let id = screen?;
        self.outputs.borrow().iter().find(|o| u64::from(o.id) == id).map(|o| o.wl.clone())
    }

    fn transform(&self, screen: u64) -> u32 {
        self.outputs.borrow().iter().find(|o| u64::from(o.id) == screen).map_or(0, Output::transform)
    }

    /// The scale a window on this screen will likely get, so that its first frame is sharp.
    fn density(&self, screen: Option<u64>) -> f64 {
        let Some(link) = self.link() else { return 1.0 };
        let outputs = self.outputs.borrow();
        let on = outputs.iter().find(|o| Some(u64::from(o.id)) == screen).or(outputs.first());
        let fractional = link.fractional.is_some() && link.viewporter.is_some();
        on.map_or(1.0, |o| if fractional { o.density() } else { o.scale().into() })
    }

    // Windows may start together before the event loop picks up the first result.
    fn modes(&self) -> Arc<OnceLock<window::Modes>> {
        let mut slot = self.modes.borrow_mut();
        let generation = self.draw.times_lost();
        if slot.0 != generation {
            *slot = (generation, Arc::default());
        }
        slot.1.clone()
    }

    fn seat(&self) -> Option<Rc<Seat>> {
        self.seat.borrow().clone()
    }

    /// The window an object belongs to, if it still does.
    fn alive(&self, of: &Of) -> Option<Rc<WlWindow>> {
        self.windows.borrow().iter().find(|w| w.is_life(of)).cloned()
    }

    fn selection(&self, kind: ClipboardKind) -> &Rc<Selection> {
        &self.clipboards[usize::from(kind == ClipboardKind::Selection)]
    }

    /// The window that keys go to. Popups with a grab have them while the compositor may leave its focus on the parent.
    fn typed_into(&self) -> Option<Rc<WlWindow>> {
        let focus = self.alive(&self.seat()?.keyboard.focus.get()?)?;
        let grabbing = self.windows();
        let grabbing = grabbing.iter().filter(|w| w.grabs() && w.is_in(&focus));
        Some(grabbing.max_by_key(|w| role::chain((*w).clone()).count()).cloned().unwrap_or(focus))
    }

    fn tell_places(&self) {
        self.windows().iter().for_each(|w| w.tell_place());
    }

    /// The popups that opened from a window, those on top first.
    fn popups_of(&self, w: &WlWindow) -> Vec<Rc<WlWindow>> {
        let mut all: Vec<_> = self.windows().iter().filter(|p| p.id() != w.id() && p.is_in(w)).cloned().collect();
        all.sort_by_key(|p| std::cmp::Reverse(role::chain(p.clone()).count()));
        all
    }

    /// The popup with a grab that lies at a place on a window, and where. The compositor sends what comes before it knows
    /// of the popup to the window.
    fn menu_at(&self, w: &WlWindow, at: Point) -> Option<(Rc<WlWindow>, Point)> {
        self.popups_of(w).into_iter().filter(|p| p.grabs()).find_map(|p| p.lies_at(w, at).map(|by| (p, by)))
    }

    /// Closes the popups with a grab that a press lies outside of. The compositor does so only for other programs'
    /// windows. `true` when there was one, which is all the press is for.
    fn press_outside(&self, on: &WlWindow) -> bool {
        let windows = self.windows();
        let outside = |p: &&Rc<WlWindow>| p.grabs() && !on.is_in(p) && !p.is_in(on);
        let Some(top) = windows.iter().filter(outside).max_by_key(|p| role::chain((*p).clone()).count()) else {
            return false;
        };
        role::chain(top.clone()).filter(|p| p.grabs()).for_each(|p| p.handler.event(WindowEvent::CloseRequested));
        true
    }

    /// Whether focus can be told by the keyboard's.
    fn has_typed_focus(&self) -> bool {
        self.seat().is_some_and(|s| s.keyboard.tells_focus())
    }

    fn focus_windows(&self, focus: Option<&WlWindow>) {
        // First the one that loses it, as Qt tells it.
        let windows = self.windows();
        for on in [false, true] {
            let same = |w: &&Rc<WlWindow>| focus.is_some_and(|f| f.is_in(w)) == on;
            windows.iter().filter(same).for_each(|w| w.set_active(on));
        }
    }

    /// Settles what a batch of events and the runtime's answers to them add up to. The keyboard's way from one window
    /// to another is a leave and an enter, and no window lost it in between.
    fn settle(&self) {
        let lost = self.seat().is_some_and(|s| s.keyboard.lost_focus());
        if self.has_typed_focus() {
            let focus = self.typed_into();
            self.focus_windows(focus.as_deref());
        } else if lost {
            self.windows().iter().for_each(|w| w.lose_focus());
        }
        self.windows().iter().for_each(|w| w.settle());
        self.desk.hyprland.settle(self);
        self.settle_access();
        let active = self.windows().iter().any(|w| w.is_active());
        if self.active.replace(active) != active {
            self.app_event(AppEvent::ApplicationStateChanged(self.application_state()));
        }
        if let Some(seat) = self.seat() {
            seat.text.sync(self);
        }
    }

    fn looks_dark(&self) -> bool {
        self.dark() == Some(true)
    }

    fn global_added(&self, registry: &WlRegistry, name: u32, interface: &str, version: u32) {
        let Some(link) = self.link() else { return };
        match interface {
            "wl_output" => self.outputs.borrow_mut().push(Output::bind(&link, registry, name, version)),
            "wl_seat" if self.seat.borrow().is_none() => {
                *self.seat.borrow_mut() = Some(Seat::bind(&link, registry, name, version));
            }
            _ => {}
        }
    }

    fn global_removed(&self, name: u32) {
        if self.seat().is_some_and(|s| s.id == name)
            && let Some(seat) = self.seat.take()
        {
            seat.let_go(self);
            if seat.keyboard.state().is_some() {
                self.app_event(AppEvent::KeyboardChanged);
            }
            seat.release();
        }
        let gone = {
            let mut outputs = self.outputs.borrow_mut();
            outputs.iter().position(|o| o.id == name).map(|i| outputs.remove(i))
        };
        if let Some(o) = gone {
            o.release();
            if let Some(lock) = &*self.desk.lock.borrow() {
                lock.take_cover(name.into());
            }
            self.windows().iter().for_each(|w| w.check_outputs());
            self.desk.toplevels.screen_gone(name.into());
            self.desk.captures.screen_gone(name.into());
            self.app_event(AppEvent::ScreensChanged);
        }
    }

    fn app_event(&self, event: AppEvent) {
        self.later(Later::App(event));
    }

    /// The app is still to hear this.
    fn will_tell(&self, event: &AppEvent) -> bool {
        self.later.borrow().iter().any(|next| matches!(next, Later::App(e) if e == event))
    }

    fn later(&self, what: Later) {
        self.later.borrow_mut().push_back(what);
    }

    #[doc(hidden)]
    pub fn miss_gpu(&self) {
        self.draw.miss_gpu();
    }

    fn missing(&self, what: &str) {
        self.complain(&format!("{what} isn't there yet on Wayland"));
    }

    fn complain(&self, what: &str) {
        // The same of another image or window is no news.
        let kind = what.split(|c: char| c.is_ascii_digit()).collect();
        if self.said.borrow_mut().insert(kind) {
            eprintln!("dux-rune: {what}");
        }
    }
}

impl Platform for RunePlatform {
    fn video_surface(&self) -> Option<Rc<dyn dux_scene::VideoSurface>> {
        Some(Rc::new(video::Video::new(self.me.clone())))
    }

    fn client_buffers(&self) -> Option<Rc<dyn dux_scene::ClientBuffers>> {
        Some(Rc::new(client::Buffers(self.me.clone())))
    }

    fn keyboard(&self) -> Option<dux_scene::KeyboardState> {
        self.seat()?.keyboard.state()
    }

    fn last_press(&self) -> Option<u64> {
        let seat = self.seat()?;
        seat.keyboard.late_press().unwrap_or_else(|| seat.last_press.get().map(|press| press.number))
    }

    fn graphics_api(&self) -> dux_scene::GraphicsApi {
        self.draw.graphics_api()
    }

    fn application_state(&self) -> ApplicationState {
        if self.active.get() { ApplicationState::Active } else { ApplicationState::Inactive }
    }

    fn plugin_name(&self) -> &'static str {
        "wayland"
    }

    fn style_hints(&self) -> dux_scene::StyleHints {
        dux_scene::StyleHints { drag_distance: Some(crate::DRAG_DISTANCE), ..Default::default() }
    }

    fn modifiers(&self) -> dux_scene::Modifiers {
        self.seat().map(|s| s.keyboard.modifiers()).unwrap_or_default()
    }

    fn supports_multiple_windows(&self) -> bool {
        true
    }

    fn rest(&self) {
        self.rest_drawing();
        self.videos.borrow_mut().retain(|v| {
            v.upgrade().is_some_and(|v| {
                v.rest();
                true
            })
        });
    }

    fn lose_gpu(&self) {
        self.draw.lose_gpu();
    }

    fn run(self: Rc<Self>, app: Box<dyn App>) -> i32 {
        let (link, queue) = match Link::connect(self.connection.take()) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("dux-rune: {e}");
                self.draw.cool_down();
                return 1;
            }
        };
        *self.link.borrow_mut() = Some(link.clone());
        for g in link.globals.contents().clone_list() {
            self.global_added(link.globals.registry(), g.name, &g.interface, g.version);
        }
        let mut run = Loop { platform: self.clone(), queue, app, link, slow: slow::SlowTurns::asked() };
        let ended = run.run();
        if let Err(e) = &ended {
            eprintln!("dux-rune: the Wayland connection failed: {e}");
        }
        drop(run);
        self.clipboards.iter().for_each(|c| c.close());
        if let Some(seat) = self.seat.take() {
            seat.release();
        }
        self.windows.take();
        self.later.take();
        self.outputs.take();
        self.link.take();
        leaving::wait(Duration::from_secs(1));
        self.draw.cool_down();
        // Qt exits with -1 (255 to the service manager) on losing an established connection.
        self.exit.take().unwrap_or(if ended.is_err() { -1 } else { 0 })
    }

    fn exit(&self, code: i32) {
        self.exit.set(Some(code));
    }

    fn waker(&self) -> Waker {
        self.wake.waker()
    }

    fn window_scale(&self, screen: Option<u64>) -> f64 {
        self.density(screen) * units::zoom()
    }

    fn watched(&self) -> Option<&dux_scene::Watched> {
        Some(&self.watched)
    }

    fn shaders(&self) -> Option<Arc<dyn ShaderMaker>> {
        Some(self.draw.shaders())
    }

    fn text(&self) -> Rc<dyn TextEngine> {
        self.draw.text()
    }

    fn screens(&self) -> Vec<Screen> {
        self.outputs.borrow().iter().filter_map(Output::screen).collect()
    }

    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        let id = self.next_id.get();
        let me = self.me.upgrade().ok_or("the platform is gone")?;
        let window = WlWindow::open(&me, id, spec, handler)?;
        self.next_id.set(id + 1);
        let all = self.windows().iter().cloned().chain([window.clone()]).collect();
        self.windows.replace(all);
        window.take_place();
        Ok(window)
    }

    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        self.selection(kind).clone()
    }

    fn dark_mode(&self) -> Option<bool> {
        self.dark()
    }

    fn double_click_ms(&self) -> u32 {
        400
    }

    fn open_url(&self, url: &str) -> bool {
        self.open_link(url)
    }

    fn beep(&self) {
        self.ring();
    }

    fn set_app_id(&self, id: &str) {
        *self.app_id.borrow_mut() = id.into();
    }

    fn activation_token(&self, done: Box<dyn FnOnce(Option<String>)>) {
        activation::token(self, done);
    }

    fn file_dialog(&self, spec: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        self.open_dialog(spec, done);
    }

    fn tray(&self, id: u64, icon: Option<TrayIcon>) {
        self.set_tray(id, icon);
    }

    fn popup_menu(&self, id: u64, _: Vec<MenuItem>, _: MenuPlace) {
        self.missing("a native menu");
        self.app_event(AppEvent::Menu { id, item: None });
    }

    fn snapshot(&self, frame: &Frame, scale: f64) -> Result<Arc<dyn dux_scene::Snapshot>, String> {
        self.draw.snapshot(frame, scale)
    }

    fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        self.draw.render(frame, scale)
    }

    fn graphics_info(&self) -> String {
        self.draw.info()
    }

    fn desktop(&self) -> Option<Rc<dyn dux_scene::Desktop>> {
        self.link()?;
        Some(self.me.upgrade()?)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Even when a whole refresh is free, the next input may already be on the wire.
/// Leave room for the last indivisible QML call to run past the deadline.
const INCUBATION_SLICE: Duration = Duration::from_millis(2);

/// As long as the app goes on by itself with what its timers queue.
const LONG_CALL: Duration = Duration::from_millis(8);

fn incubation_stop(now: Instant, until: Instant, due: Option<Instant>) -> Instant {
    crate::budget::stop(now, until.min(now + INCUBATION_SLICE), due)
}

#[test]
fn incubation_yields_to_input_even_between_refreshes() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    assert_eq!(incubation_stop(now, now + ms(16), None), now + ms(2));
    assert_eq!(incubation_stop(now, now + ms(16), Some(now)), now + ms(1));
    assert_eq!(incubation_stop(now, now, None), now);
}

struct Loop {
    platform: Rc<RunePlatform>,
    queue: EventQueue<State>,
    app: Box<dyn App>,
    link: Rc<Link>,
    slow: slow::SlowTurns,
}

impl Loop {
    fn run(&mut self) -> Result<(), String> {
        let mut state = State { platform: self.platform.clone() };
        // Outputs answer to the first, what they are asked in turn to the second.
        for _ in 0..2 {
            self.queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        }
        self.platform.later.borrow_mut().clear();
        self.app.start();
        // Whether anything reached the runtime since the app last woke.
        let mut budget = pace::Budget::default();
        let mut busy = true;
        // When the last call of the app began, if that was a long one.
        let mut long = None;
        let mut long_draw = false;
        let mut polled = false;
        let mut lock_wait: Option<(Duration, Instant)> = None;
        while self.platform.exit.get().is_none() {
            // What takes the keyboard waits for an answer to what was only just sent.
            if self.platform.poll_keyboard.take() || (long_draw || long.is_some()) && !polled {
                // The compositor may have asked for a frame in the meantime.
                self.wait(Some(Instant::now())).map_err(|e| e.to_string())?;
            }
            busy |= self.queue.dispatch_pending(&mut state).map_err(|e| e.to_string())? > 0;
            busy |= self.repeat_key();
            busy |= self.platform.seat().is_some_and(|s| s.keyboard.held_too_long(Instant::now()));
            busy |= self.drain();
            self.platform.settle();
            busy |= self.drain();
            let woken = self.platform.wake.take();
            // An Escape sent before a request may close what the request opens.
            if woken && self.app.collect() {
                self.catch_up(&mut state)?;
            }
            let mut first_picture = self.platform.map_keyboard.take();
            if woken {
                for w in self.platform.windows().iter() {
                    first_picture |= w.take_up();
                }
                self.platform.desk.captures.resume();
                self.platform.hear_services();
                self.platform.hear_access();
                self.drain();
            }
            busy |= woken || self.app.deadline().is_some_and(|d| d <= Instant::now());
            // Two long calls in a row would stop what moves for both. While nothing does, a frame in between would only
            // delay the one with all they did.
            let frame_first =
                long.take().is_some_and(|began| self.platform.windows().iter().any(|w| w.was_moving(began)));
            // A callback posted by the first lock frame can release the sleep inhibitor.
            // Keep dispatching input and drawing while it reaches the screen, each step
            // of that for a limited time.
            let confirmed = self.platform.desk.lock.borrow().as_ref().is_some_and(|l| l.confirmed());
            let windows = self.platform.windows();
            let limit = windows.iter().filter(|_| confirmed).filter_map(|w| w.lock_picture_pending()).max();
            if lock_wait.map(|(limit, _)| limit) != limit {
                lock_wait = limit.map(|limit| (limit, Instant::now() + limit));
            }
            let waiting = lock_wait.map(|(_, until)| until).filter(|until| *until > Instant::now());
            if busy && !frame_first && !first_picture && waiting.is_none() {
                busy = false;
                let start = Instant::now();
                self.app.wake();
                busy |= self.platform.seat().is_some_and(|s| s.keyboard.deliver(&self.platform, self.app.settled()));
                long = (start.elapsed() >= LONG_CALL).then_some(start);
                busy |= self.drain();
                self.platform.settle();
            }
            let start = Instant::now();
            // Polling twice before drain would queue the same readable source twice.
            polled = false;
            let drew = self.draw();
            long_draw = drew && start.elapsed() >= LONG_CALL;
            self.slow.drew(start);
            if drew {
                budget.drew(start, Instant::now());
                busy = true;
                // The next turn may be long, and the picture is ready.
                _ = self.link.conn.flush();
            }
            if let Some(until) = waiting {
                self.wait_for_events(Some(until), None).map_err(|e| e.to_string())?;
                polled = true;
                busy = true;
                continue;
            }
            let mut retry = None;
            let pending = self.app.has_incubators() && self.platform.exit.get().is_none();
            if !pending {
                budget.nothing_loads();
            }
            if pending
                && !self.platform.presented.get()
                && let Some(limit) = self.platform.windows().iter().filter_map(|w| w.first_until()).min()
                && limit > Instant::now()
            {
                // The configure that lets us draw might already be on the wire.
                // Keep polling it on busy turns too. A windowless loader may
                // itself be responsible for creating the first window.
                retry = Some(limit);
                if busy {
                    self.wait(Some(start)).map_err(|e| e.to_string())?;
                    polled = true;
                }
            } else if pending {
                // Flush commits before using spare time. The compositor
                // can present while the UI thread prepares future rows.
                _ = self.link.conn.flush();
                let now = Instant::now();
                let grid = self
                    .platform
                    .windows()
                    .iter()
                    .filter_map(|w| w.refresh_grid())
                    .min_by_key(|g| g.next(now))
                    .unwrap_or(pace::Grid { seen: start, refresh: crate::budget::REFRESH });
                let (until, next) = budget.until(now, grid);
                let stop = incubation_stop(now, until, self.app.deadline());
                if stop > now {
                    self.app.incubate_until(stop);
                    // A busy turn dispatches queued events but never reads the
                    // socket. Poll without blocking before starting another.
                    self.wait(Some(now)).map_err(|e| e.to_string())?;
                    polled = true;
                    busy = true;
                }
                if self.app.has_incubators() {
                    retry = Some(next);
                }
            }
            if !busy && self.platform.exit.get().is_none() {
                let now = Instant::now();
                // Nor is it still while a window waits for its first picture.
                let opens = self.platform.windows().iter().filter_map(|w| w.opens_until()).max();
                let still = budget.still().map(|at| opens.map_or(at, |until| at.max(until)));
                if still.is_some_and(|at| at <= now) && retry.is_none() {
                    // Short, for input to be heard in between.
                    if self.app.idle(now + crate::budget::IDLE_SLICE) {
                        retry = Some(now);
                    }
                } else if self.app.idle(now) {
                    retry = retry.into_iter().chain(still).min();
                }
                // Windows that are still let go of their images.
                let opens = opens.filter(|until| *until > now);
                let rests = opens.or_else(|| self.platform.windows().iter().filter_map(|w| w.rest(now)).min());
                let rests = rests.into_iter().chain(self.platform.rest_the_gpu(now));
                self.wait(retry.into_iter().chain(rests).min()).map_err(|e| e.to_string())?;
                polled = true;
            }
        }
        // The last requests, like the end of a drag, still go out.
        _ = self.link.conn.flush();
        Ok(())
    }

    /// Handles the input that is there already.
    fn catch_up(&mut self, state: &mut State) -> Result<(), String> {
        self.wait(Some(Instant::now())).map_err(|e| e.to_string())?;
        self.queue.dispatch_pending(state).map_err(|e| e.to_string())?;
        self.drain();
        self.platform.settle();
        self.drain();
        Ok(())
    }

    fn repeat_key(&self) -> bool {
        self.platform.seat().is_some_and(|s| s.keyboard.repeat(&self.platform, Instant::now()))
    }

    fn drain(&mut self) -> bool {
        let mut any = false;
        // Handling one may queue more. Those run in the same turn.
        while let Some(next) = { self.platform.later.borrow_mut().pop_front() } {
            any = true;
            match next {
                Later::App(e) => self.app.event(e),
                Later::Call(f) => f(),
                Later::Window(w, e) => {
                    let closed = e == WindowEvent::Closed;
                    w.handler.event(e);
                    if closed {
                        let left = self.platform.windows().iter().filter(|o| o.id() != w.id()).cloned().collect();
                        self.platform.windows.replace(left);
                    }
                }
            }
        }
        any
    }

    /// Gives each window its turn that has something to do. One can give another something to do.
    fn draw(&mut self) -> bool {
        let mut any = false;
        self.platform.clients.settle(&self.platform);
        while self.turns() {
            any = true;
        }
        if any {
            self.platform.draw.send();
        }
        if self.platform.state_changed.replace(false) || any {
            self.platform.windows().iter().for_each(|w| w.deliver());
        }
        if any {
            // Or a window that has nothing more to draw keeps what the lost GPU left of it.
            self.platform.draw.notice_loss();
        }
        any
    }

    fn turns(&self) -> bool {
        let mut any = false;
        for w in self.platform.windows().iter() {
            let now = Instant::now();
            if w.next(now).is_some_and(|at| at <= now) {
                w.turn();
                any = true;
            }
        }
        any
    }

    fn wait(&self, retry: Option<Instant>) -> Result<(), WaylandError> {
        self.wait_for_events(retry, self.app.deadline())
    }

    fn wait_for_events(&self, retry: Option<Instant>, deadline: Option<Instant>) -> Result<(), WaylandError> {
        let full = match self.queue.flush() {
            Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => true,
            other => other.map(|()| false)?,
        };
        // Without one there are events to dispatch already.
        let Some(read) = self.queue.prepare_read() else { return Ok(()) };
        let now = Instant::now();
        // A pending wake must not keep the compositor socket unread.
        let retry = if self.platform.wake.is_pending() { Some(now) } else { retry };
        let windows = self.platform.windows();
        let again = self.platform.seat().and_then(|s| s.keyboard.next());
        let next = windows.iter().filter_map(|w| w.next(now)).chain(deadline).chain(again).chain(retry).min();
        let timeout = next.and_then(|at| Timespec::try_from(at.saturating_duration_since(now)).ok());
        let events = if full { PollFlags::IN | PollFlags::OUT } else { PollFlags::IN };
        let fd = read.connection_fd();
        let sources = self.platform.watched.sources();
        let wake = self.platform.wake.fd().map(|wake| PollFd::from_borrowed_fd(wake, PollFlags::IN));
        let watched = sources.iter().map(|s| {
            let writes = if s.writes() { PollFlags::OUT } else { PollFlags::empty() };
            PollFd::from_borrowed_fd(s.descriptor(), PollFlags::IN | writes)
        });
        let mut fds: Vec<_> = [PollFd::from_borrowed_fd(fd, events)].into_iter().chain(watched).chain(wake).collect();
        self.slow.ends();
        let polled = poll(&mut fds, timeout.as_ref());
        self.slow.begins();
        match polled {
            Err(rustix::io::Errno::INTR) => return Ok(()),
            other => other.map_err(|e| WaylandError::Io(e.into()))?,
        };
        if fds.get(1 + sources.len()).is_some_and(|fd| !fd.revents().is_empty()) {
            self.platform.wake.drain();
        }
        for (source, _) in sources.iter().zip(&fds[1..]).filter(|(_, fd)| !fd.revents().is_empty()) {
            let source = source.clone();
            self.platform.later(Later::Call(Box::new(move || source.ready())));
        }
        if !(fds[0].revents() - PollFlags::OUT).is_empty() {
            match read.read() {
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                other => {
                    other?;
                }
            }
        }
        Ok(())
    }
}

impl Linux for RunePlatform {
    fn services(&self) -> &services::Services {
        &self.services
    }
    fn app_event(&self, e: AppEvent) {
        self.app_event(e)
    }
    fn call(&self, f: Box<dyn FnOnce()>) {
        self.later(Later::Call(f))
    }
    fn give_token(&self, token: String) {
        self.tokens.give(token)
    }
    fn warn(&self, what: &str) {
        self.complain(what)
    }
    fn dialog_parent(&self, id: u64, parent: Option<u64>) -> (String, Option<ZxdgExportedV2>) {
        // Only toplevels can be exported: anything else is a protocol error.
        let toplevel = |w| role::chain(w).find(|w| w.top(|_| ()).is_some());
        let given = parent.and_then(|id| self.window(id)).and_then(toplevel);
        let window = given.or_else(|| self.typed_into().and_then(toplevel));
        let exported = self
            .link()
            .zip(window.and_then(|w| w.surface()))
            .and_then(|(link, surface)| Some(link.exporter.as_ref()?.export_toplevel(&surface, &link.qh, id)));

        (String::new(), exported)
    }
}
use rune_wayland::xdg::foreign::zv2::client::zxdg_exported_v2::{self, ZxdgExportedV2};
impl RunePlatform {
    pub(super) fn ring(&self) {
        let surface = self.typed_into().and_then(|w| w.surface());
        if let Some(bell) = self.link().as_ref().and_then(|l| l.bell.as_ref()) {
            bell.ring(surface.as_ref());
        }
    }
}

impl rune_wayland::Dispatch<ZxdgExportedV2, u64> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        dialog: &u64,
        _: &rune_wayland::Connection,
        _: &rune_wayland::QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            state.platform.dialog_exported(*dialog, &handle);
        }
    }
}

impl RunePlatform {
    /// Gives the windows on screen a tree while one is wanted.
    fn settle_access(&self) {
        let on = self.sentinel.is_on();
        if self.sentinel.given.replace(on) || on {
            self.windows().iter().for_each(|w| w.settle_access(on));
        }
    }

    fn hear_access(&self) {
        if self.sentinel.given.get() {
            self.windows().iter().for_each(|w| w.hear_access());
        }
    }
}
