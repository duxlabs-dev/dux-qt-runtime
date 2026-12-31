//! Windows and X11 share Rune's window loop, input and frame scheduling.
//!
//! rune-window delivers events one at a time through [`Loop`] and queues those that arrive while one is being handled.
//! Events made here go through [`RunePlatform::later`]. Together that keeps the promise that the runtime is never
//! called from inside a call it made.

#[cfg(windows)]
#[path = "../windows/mod.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "../x11/mod.rs"]
mod system;
#[cfg(target_os = "linux")]
use crate::services::Linux;
use system::System;
mod keys;
mod window;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use std::time::Instant;

use dux_scene::{
    App, AppEvent, ApplicationState, Clipboard, ClipboardKind, FileDialog, Frame, MenuItem, MenuPlace, Modifiers,
    Pixels, Platform, Point, Rect, Screen, ShaderMaker, Size, TextEngine, TrayIcon, Waker, Window, WindowEvent,
    WindowHandler, WindowSpec,
};
use rune_window::application::ApplicationHandler;
use rune_window::event::{StartCause, WindowEvent as RuneEvent};
use rune_window::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use rune_window::monitor::MonitorHandle;

use rune_window::window::WindowId;

use crate::offscreen::Offscreen;
#[cfg(windows)]
use crate::render::ExternalFrame;
use crate::wake::{Wake, WakeState};
use crate::zoom::zoom;
use window::Win;

enum Later {
    App(AppEvent),
    #[cfg(windows)]
    Drop(Rc<Win>, dux_scene::DropEvent),
    #[cfg(target_os = "linux")]
    Call(Box<dyn FnOnce()>),
    Window(Rc<Win>, WindowEvent),
    Show(Rc<Win>),
}

pub struct RunePlatform {
    me: Weak<Self>,
    draw: Offscreen,
    wake: Arc<WakeState>,
    windows: RefCell<HashMap<WindowId, Rc<Win>>>,
    later: RefCell<VecDeque<Later>>,
    exit: Cell<Option<i32>>,
    system: System,
    next_id: Cell<u64>,
    /// Popups that hold the keyboard, each opened from the one before.
    grabs: RefCell<Vec<Rc<Win>>>,
    /// The press closed popups and went no further. Neither may its release.
    swallowed: Cell<bool>,
    /// What was asked for and isn't there, said once each.
    said: RefCell<BTreeSet<String>>,
}

scoped_tls::scoped_thread_local! {
    /// The loop, while one of its callbacks runs. Windows can only be made then.
    static LOOP: ActiveEventLoop
}

impl RunePlatform {
    pub fn new() -> Rc<Self> {
        let draw = Offscreen::default();
        // While the config loads.
        draw.warm_up();
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            draw,
            wake: Arc::default(),
            windows: RefCell::default(),
            later: RefCell::default(),
            exit: Cell::new(None),
            system: System::default(),
            next_id: Cell::new(1),
            grabs: RefCell::default(),
            swallowed: Cell::new(false),
            said: RefCell::default(),
        })
    }

    #[cfg(windows)]
    /// Sets, replaces or removes what `TextureSource::External(id)` draws. The windows that show it repaint.
    pub fn set_external(&self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.draw.set_external(id, frame)?;
        self.windows.borrow().values().for_each(|w| w.external_changed(id));
        Ok(())
    }

    fn window(&self, id: u64) -> Option<Rc<Win>> {
        self.windows.borrow().values().find(|w| w.id() == id).cloned()
    }

    /// The popup that gets the keys.
    fn grabber(&self) -> Option<Rc<Win>> {
        self.grabs.borrow().last().cloned()
    }

    fn grab(&self, w: &Rc<Win>) {
        self.grabs.borrow_mut().push(w.clone());
        self.watch_presses();
    }

    /// Whether the window had a grab.
    fn ungrab(&self, w: &Win) -> bool {
        let mut grabs = self.grabs.borrow_mut();
        let before = grabs.len();
        grabs.retain(|g| g.id() != w.id());
        if before != 0 && grabs.is_empty() {
            self.stop_watching();
        }
        grabs.len() != before
    }

    /// Asks the popups with a grab to close, but for those that `at` belongs to. Whether there were any.
    fn dismiss(&self, at: Option<Rc<Win>>) -> bool {
        let grabs = self.grabs.borrow();
        let mut keep = 0;
        let mut at = at;
        while let Some(w) = at {
            let found = grabs.iter().position(|g| g.id() == w.id());
            if let Some(i) = found {
                keep = i + 1;
                break;
            }
            at = w.popup_parent();
        }
        grabs[keep..].iter().rev().for_each(|g| g.later(WindowEvent::CloseRequested));
        grabs.len() > keep
    }

    /// Whether a press in a window's content did nothing but close popups, as under Qt.
    fn swallows_press(&self, at: &Win) -> bool {
        let swallow = self.dismiss(self.window(at.id()));
        self.swallowed.set(swallow);
        swallow
    }

    fn later(&self, what: Later) {
        self.later.borrow_mut().push_back(what);
        self.wake.wake();
    }

    fn complain(&self, what: &str) {
        if self.said.borrow_mut().insert(what.into()) {
            eprintln!("dux-rune: {what}");
        }
    }

    fn with_loop<R>(&self, f: impl FnOnce(&ActiveEventLoop) -> R) -> Option<R> {
        LOOP.is_set().then(|| LOOP.with(f))
    }
}

impl Platform for RunePlatform {
    #[cfg(windows)]
    fn modifiers(&self) -> Modifiers {
        let all = [Modifiers::SHIFT, Modifiers::CONTROL, Modifiers::ALT, Modifiers::META];
        all.into_iter().zip(system::ffi::held()).filter(|m| m.1).fold(Modifiers::NONE, |held, m| held.with(m.0))
    }

    #[cfg(windows)]
    fn style_hints(&self) -> dux_scene::StyleHints {
        dux_scene::StyleHints {
            cursor_flash_ms: Some(system::ffi::caret_flash_ms()),
            keyboard_repeat_hz: system::ffi::repeat_rate(),
            password_character: Some('●'),
            drag_distance: Some(crate::DRAG_DISTANCE),
            less_motion: system::ffi::less_motion(),
            more_contrast: system::ffi::more_contrast(),
            ..Default::default()
        }
    }

    #[cfg(windows)]
    fn application_font(&self) -> dux_scene::FontSpec {
        // As Qt has it there: 9 points.
        dux_scene::FontSpec {
            families: ["Segoe UI".into()].into_iter().collect(),
            pixel_size: 12.0,
            ..Default::default()
        }
    }

    #[cfg(windows)]
    fn application_state(&self) -> ApplicationState {
        if system::ffi::is_active() { ApplicationState::Active } else { ApplicationState::Inactive }
    }

    #[cfg(windows)]
    fn plugin_name(&self) -> &'static str {
        "windows"
    }

    #[cfg(target_os = "linux")]
    fn plugin_name(&self) -> &'static str {
        "xcb"
    }
    #[cfg(target_os = "linux")]
    fn application_state(&self) -> ApplicationState {
        if self.system.active.get().is_some() { ApplicationState::Active } else { ApplicationState::Inactive }
    }
    #[cfg(target_os = "linux")]
    fn modifiers(&self) -> Modifiers {
        self.system.modifiers.get()
    }

    #[cfg(target_os = "linux")]
    fn style_hints(&self) -> dux_scene::StyleHints {
        dux_scene::StyleHints { drag_distance: Some(crate::DRAG_DISTANCE), ..Default::default() }
    }
    fn supports_multiple_windows(&self) -> bool {
        true
    }

    fn rest(&self) {
        self.draw.rest();
    }

    fn lose_gpu(&self) {
        self.draw.lose_gpu();
    }

    fn run(self: Rc<Self>, app: Box<dyn App>) -> i32 {
        let mut builder = EventLoop::<Wake>::with_user_event();
        #[cfg(target_os = "linux")]
        rune_window::platform::x11::EventLoopBuilderExtX11::with_x11(&mut builder);
        let events = match builder.build() {
            Ok(e) => e,
            Err(e) => {
                eprintln!("dux-rune: no event loop: {e}");
                return 1;
            }
        };
        *self.wake.proxy.lock().unwrap_or_else(|e| e.into_inner()) = Some(events.create_proxy());
        let mut run = Loop {
            platform: self.clone(),
            state: self.application_state(),
            app,
            started: false,
            busy: true,
            moved: false,
            budget: crate::budget::Budget::default(),
        };
        if let Err(e) = events.run_app(&mut run) {
            eprintln!("dux-rune: the event loop failed: {e}");
            self.exit.set(self.exit.get().or(Some(1)));
        }
        drop(run);
        self.finish();
        self.grabs.take();
        self.windows.borrow_mut().clear();
        self.later.borrow_mut().clear();
        self.draw.cool_down();
        self.exit.get().unwrap_or(0)
    }

    fn exit(&self, code: i32) {
        self.exit.set(Some(code));
        #[cfg(windows)]
        // It would keep the loop from ending.
        system::ffi::end_menu();
        self.wake.wake();
    }

    fn waker(&self) -> Waker {
        let state = self.wake.clone();
        Arc::new(move || state.wake())
    }

    fn shaders(&self) -> Option<Arc<dyn ShaderMaker>> {
        Some(self.draw.shaders())
    }

    fn text(&self) -> Rc<dyn TextEngine> {
        self.draw.text()
    }

    fn screens(&self) -> Vec<Screen> {
        self.with_loop(|l| l.available_monitors().map(|m| screen(&m)).collect()).unwrap_or_default()
    }

    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let window = self
            .with_loop(|l| Win::open(self.me.clone(), l, id, &spec, handler))
            .ok_or("windows open once the event loop runs")??;
        self.windows.borrow_mut().insert(window.rune_id(), window.clone());
        Ok(window)
    }

    #[cfg(windows)]
    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        match kind {
            ClipboardKind::Clipboard => self.system.clipboard.clone(),
            ClipboardKind::Selection => self.system.selection.clone(),
        }
    }

    #[cfg(windows)]
    fn dark_mode(&self) -> Option<bool> {
        system::ffi::dark_mode()
    }

    #[cfg(windows)]
    fn double_click_ms(&self) -> u32 {
        system::ffi::double_click_ms()
    }

    #[cfg(windows)]
    fn open_url(&self, url: &str) -> bool {
        system::ffi::open_url(url)
    }

    #[cfg(windows)]
    fn beep(&self) {
        system::ffi::beep();
    }

    #[cfg(windows)]
    /// What a program is to the taskbar follows from its file, as with Qt.
    fn set_app_id(&self, _: &str) {}

    #[cfg(windows)]
    fn file_dialog(&self, spec: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let label = |(name, patterns): (String, Vec<String>)| match name.as_str() {
            "" => (patterns.join(" "), patterns.join(";")),
            name => (format!("{name} ({})", patterns.join(" ")), patterns.join(";")),
        };
        let ask = system::ffi::Ask {
            kind: spec.kind,
            title: spec.title,
            folder: spec.folder,
            name: spec.name,
            filter: spec.filter.min(spec.filters.len().saturating_sub(1)),
            filters: spec.filters.into_iter().map(label).collect(),
            accept: spec.accept,
            owner: spec.parent.and_then(|w| self.window(w.id())).and_then(|w| w.hwnd()),
        };
        let (told, wake) = (self.system.told.0.clone(), self.wake.clone());
        let closer = system::ffi::open_dialog(ask, move |what| {
            // Nobody is left to hear it at the end of the program.
            let _ = told.send((id, what));
            wake.wake();
        });
        let link = spec.link;
        let close = closer.clone();
        link.on_close(move || close.close());
        self.system.dialogs.borrow_mut().insert(id, Dialog { done, link, closer });
    }

    #[cfg(windows)]
    fn tray(&self, id: u64, icon: Option<TrayIcon>) {
        let known = self.system.trays.borrow().all.iter().find(|(_, t)| t.0 == id).map(|(n, t)| (*n, t.1.clone()));
        let Some(icon) = icon else {
            let gone = known.and_then(|(n, _)| self.system.trays.borrow_mut().all.remove(&n));
            return drop(gone);
        };
        let tray = match known {
            Some((_, tray)) => tray,
            None => {
                let Some(helper) = self.helper() else { return self.complain("no window for the tray") };
                let mut trays = self.system.trays.borrow_mut();
                let number = (1..=u16::MAX).map(|n| trays.last.wrapping_add(n)).find(|n| !trays.all.contains_key(n));
                let Some(number) = number else { return };
                trays.last = number;
                let tray = Rc::new(menu::Tray::new(helper, number));
                trays.all.insert(number, (id, tray.clone()));
                tray
            }
        };
        if !tray.update(icon) {
            self.complain("there is no tray, or it takes no icon");
        }
    }

    #[cfg(windows)]
    fn popup_menu(&self, id: u64, items: Vec<MenuItem>, at: MenuPlace) {
        let (me, owner, at) = match at {
            MenuPlace::Pointer => (self.me.clone(), None, None),
            MenuPlace::Window { window, at } => {
                let w = self.window(window.id());
                (self.me.clone(), w.as_ref().and_then(|w| w.hwnd()), w.and_then(|w| w.on_desktop(at)))
            }
        };
        let Some(helper) = self.helper() else {
            return self.later(Later::App(AppEvent::Menu { id, item: None }));
        };
        helper.soon(move || {
            if let Some(p) = me.upgrade() {
                let item = p.choose(&items, owner, at.unwrap_or_else(system::ffi::pointer));
                p.later(Later::App(AppEvent::Menu { id, item }));
            }
        });
    }

    #[cfg(target_os = "linux")]
    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        self.board(kind)
    }
    #[cfg(target_os = "linux")]
    fn dark_mode(&self) -> Option<bool> {
        self.dark()
    }
    #[cfg(target_os = "linux")]
    fn double_click_ms(&self) -> u32 {
        400
    }
    #[cfg(target_os = "linux")]
    fn open_url(&self, url: &str) -> bool {
        self.open_link(url)
    }
    #[cfg(target_os = "linux")]
    fn beep(&self) {
        eprint!("\x07");
    }
    #[cfg(target_os = "linux")]
    fn set_app_id(&self, id: &str) {
        self.system.app_id.replace(id.to_owned());
    }
    #[cfg(target_os = "linux")]
    fn file_dialog(&self, spec: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        self.open_dialog(spec, done)
    }
    #[cfg(target_os = "linux")]
    fn tray(&self, id: u64, icon: Option<TrayIcon>) {
        self.set_tray(id, icon);
    }
    #[cfg(target_os = "linux")]
    fn popup_menu(&self, id: u64, _: Vec<MenuItem>, _: MenuPlace) {
        self.complain("no native menu on X11");
        self.later(Later::App(AppEvent::Menu { id, item: None }));
    }
    fn snapshot(&self, frame: &Frame, scale: f64) -> Result<Arc<dyn dux_scene::Snapshot>, String> {
        self.draw.snapshot(frame, scale)
    }

    fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        self.draw.render(frame, scale)
    }

    fn graphics_api(&self) -> dux_scene::GraphicsApi {
        self.draw.graphics_api()
    }

    fn graphics_info(&self) -> String {
        self.draw.info()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// How the pixels of the desktop become QML's units on a monitor. As in Qt a monitor's corner stays where the system has
/// it, so that monitors of different scales don't come to lie on top of each other.
#[derive(Clone, Copy)]
struct Units {
    corner: Point,
    scale: f64,
}

impl Units {
    fn of(m: &MonitorHandle) -> Self {
        let p = m.position();
        Self { corner: Point::new(p.x.into(), p.y.into()), scale: m.scale_factor() * zoom() }
    }

    fn point(self, p: Point) -> Point {
        let (c, k) = (self.corner, self.scale);
        Point::new((c.x + (p.x - c.x) / k).round(), (c.y + (p.y - c.y) / k).round())
    }

    fn pixel(self, p: Point) -> Point {
        let (c, k) = (self.corner, self.scale);
        Point::new((c.x + (p.x - c.x) * k).round(), (c.y + (p.y - c.y) * k).round())
    }

    fn rect(self, r: Rect) -> Rect {
        let p = self.point(Point::new(r.x, r.y));
        Rect::new(p.x, p.y, (r.w / self.scale).round(), (r.h / self.scale).round())
    }
}

fn geometry(m: &MonitorHandle) -> Rect {
    let (p, s) = (m.position(), m.size());
    Rect::new(p.x.into(), p.y.into(), s.width.into(), s.height.into())
}
#[cfg(windows)]
use system::{Dialog, menu};
use system::{screen, screen_id};

struct Loop {
    state: ApplicationState,
    platform: Rc<RunePlatform>,
    app: Box<dyn App>,
    started: bool,
    /// Something happened since the app last woke.
    busy: bool,
    /// A window drew since they were all still.
    moved: bool,
    budget: crate::budget::Budget,
}

impl Loop {
    /// Lends the loop to the platform for as long as `f` runs.
    fn enter(&mut self, l: &ActiveEventLoop, f: impl FnOnce(&mut Self)) {
        LOOP.set(l, || f(self));
        if self.platform.exit.get().is_some() {
            l.exit();
        }
    }

    fn drain(&mut self) {
        self.platform.poll_system();
        // Handling one may queue more. Those run in the same turn.
        while let Some(next) = { self.platform.later.borrow_mut().pop_front() } {
            self.busy = true;
            match next {
                Later::App(e) => self.app.event(e),
                Later::Show(w) => w.show_now(),
                #[cfg(target_os = "linux")]
                Later::Call(f) => f(),
                #[cfg(windows)]
                Later::Drop(w, e) => w.dropped(e),
                Later::Window(w, e) => {
                    let closed = e == WindowEvent::Closed;
                    w.handler.event(e);
                    if closed {
                        self.platform.windows.borrow_mut().remove(&w.rune_id());
                    }
                }
            }
        }
    }

    /// What the app does between events, and when it wants to be asked again.
    fn turn(&mut self, l: &ActiveEventLoop) {
        let mut retry = None;
        self.enter(l, |s| {
            s.drain();
            #[cfg(target_os = "linux")]
            {
                s.busy |= s.platform.hear_windows(l);
            }
            let state = s.platform.application_state();
            if state != s.state {
                s.state = state;
                s.app.event(AppEvent::ApplicationStateChanged(state));
                s.busy = true;
            }
            // Cleared ahead of the call, so that a wake during it leads to another.
            let woken = s.platform.wake.pending.swap(false, Ordering::AcqRel);
            if s.busy || woken || s.app.deadline().is_some_and(|d| d <= Instant::now()) {
                s.busy = false;
                s.app.collect();
                s.app.wake();
                s.drain();
            }
            retry = s.budget.spare(&mut *s.app, &mut s.busy, |now| {
                let windows = s.platform.windows.borrow();
                windows.values().filter_map(|w| w.refresh_grid()).min_by_key(|g| g.next(now))
            });
        });
        let windows = self.platform.windows.borrow();
        let next = windows.values().filter_map(|w| w.next_turn()).min();
        let still = windows.values().filter_map(|w| w.rest()).min();
        if still.is_some() {
            self.moved = true;
        } else if std::mem::take(&mut self.moved) {
            self.platform.draw.rest();
        }
        l.set_control_flow(match [self.app.deadline(), next, still, retry].into_iter().flatten().min() {
            _ if self.busy => ControlFlow::Poll,
            Some(d) => ControlFlow::WaitUntil(d),
            None => ControlFlow::Wait,
        });
    }
}

impl ApplicationHandler<Wake> for Loop {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        self.busy |= matches!(cause, StartCause::ResumeTimeReached { .. });
    }

    fn resumed(&mut self, l: &ActiveEventLoop) {
        if !std::mem::replace(&mut self.started, true) {
            self.enter(l, |s| {
                s.app.start();
                s.drain();
            });
        }
    }

    fn user_event(&mut self, _l: &ActiveEventLoop, Wake: Wake) {
        self.busy = true;
        // Windows' own loops deliver events, but never come to wait as ours does.
        #[cfg(windows)]
        if self.platform.system.ticks.borrow().is_some() {
            self.turn(_l);
            self.platform.windows.borrow().values().for_each(|w| w.pace());
        }
    }

    #[cfg(target_os = "linux")]
    fn device_event(
        &mut self,
        l: &ActiveEventLoop,
        _: rune_window::event::DeviceId,
        event: rune_window::event::DeviceEvent,
    ) {
        use rune_window::event::DeviceEvent;
        if matches!(event,DeviceEvent::Button{state,..} if state.is_pressed())
            && self.platform.system.inside.get().is_none()
            && self.platform.grabber().is_some()
        {
            self.enter(l, |s| {
                s.platform.dismiss(None);
            });
        }
    }

    fn window_event(&mut self, l: &ActiveEventLoop, id: WindowId, event: RuneEvent) {
        let Some(w) = ({ self.platform.windows.borrow().get(&id).cloned() }) else { return };
        self.enter(l, |s| {
            s.busy = true;
            #[cfg(target_os = "linux")]
            match event {
                RuneEvent::CursorEntered { .. } | RuneEvent::CursorMoved { .. } => {
                    s.platform.system.inside.set(Some(id))
                }
                RuneEvent::CursorLeft { .. } if s.platform.system.inside.get() == Some(id) => {
                    s.platform.system.inside.set(None)
                }
                _ => {}
            }
            #[cfg(windows)]
            if matches!(event, RuneEvent::ThemeChanged(_)) {
                s.platform.look_changed();
            }
            if matches!(event, RuneEvent::RedrawRequested) {
                let start = Instant::now();
                w.event(event);
                s.budget.drew(start, Instant::now());
            } else {
                w.event(event);
            }
            s.drain();
        });
    }

    fn about_to_wait(&mut self, l: &ActiveEventLoop) {
        self.turn(l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_keep_their_corners() {
        let units = Units { corner: Point::new(1920.0, -100.0), scale: 1.5 };
        assert_eq!(units.point(Point::new(1920.0, -100.0)), Point::new(1920.0, -100.0));
        assert_eq!(units.point(Point::new(2220.0, 200.0)), Point::new(2120.0, 100.0));
        assert_eq!(units.pixel(Point::new(2120.0, 100.0)), Point::new(2220.0, 200.0));
        let r = units.rect(Rect::new(1920.0, -100.0, 2560.0, 1440.0));
        assert_eq!([r.x, r.y, r.w, r.h], [1920.0, -100.0, 1707.0, 960.0]);
    }
}
