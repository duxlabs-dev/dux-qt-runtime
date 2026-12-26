//! macOS: windows, input and the desktop, on Rune's window layer.
//!
//! rune-window delivers AppKit's events one at a time through [`Loop`] and queues those that arrive while one is being
//! handled. Events made here go through [`RunePlatform::later`]. Together that keeps the promise that the runtime is
//! never called from inside a call it made.

#![allow(clippy::multiple_unsafe_ops_per_block, reason = "a chain of messages to one object shares its reason")]

mod access;
mod clip;
mod dialog;
mod drag;
mod early;
mod ffi;
mod icons;
mod image;
mod keys;
mod menu;
mod open;
mod symbols;
mod system;
mod video;
mod window;

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use dux_scene::{
    App, AppEvent, ApplicationState, Clipboard, ClipboardKind, DropEvent, FileDialog, FileDialogLink, Frame,
    InputEvent, MenuItem, MenuPlace, Pixels, Platform, Rect, Screen, ShaderMaker, Size, TextEngine, ThemeIcons,
    TrayIcon, Waker, Window, WindowEvent, WindowHandler, WindowSpec,
};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSEvent, NSEventMask, NSEventType, NSFont, NSScreen, NSWorkspace};
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayMode, CGDisplayScreenSize, CGDisplaySerialNumber,
    CGMainDisplayID,
};
use objc2_foundation::{NSPoint, NSPointInRect};
use rune_window::application::ApplicationHandler;
use rune_window::event::{StartCause, WindowEvent as RuneEvent};
use rune_window::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use rune_window::platform::macos::{
    ActiveEventLoopExtMacOS, EventLoopBuilderExtMacOS, set_reopen_handler, set_should_terminate_handler,
    set_standard_menu_action_handler, work_interval,
};
use rune_window::window::WindowId;

use crate::offscreen::Offscreen;
use crate::render::ExternalFrame;
use crate::wake::{Wake, WakeState};
use clip::MacClipboard;
use early::EarlyWindow;
use ffi::{LookWatch, Monitor, Notified};
use menu::{Menu, Tray};
use window::MacWindow;

enum Later {
    App(AppEvent),
    Window(Rc<MacWindow>, WindowEvent),
    Show(Rc<MacWindow>),
    Input(Rc<MacWindow>, InputEvent),
    Files(Box<dyn FnOnce(Option<Vec<PathBuf>>)>, Option<Vec<PathBuf>>),
    Filter(FileDialogLink, usize),
}

pub struct RunePlatform {
    me: Weak<Self>,
    draw: Offscreen,
    wake: Arc<WakeState>,
    windows: RefCell<HashMap<WindowId, Rc<MacWindow>>>,
    /// As they were at the last change. The window server takes milliseconds to answer for each.
    screens: RefCell<Option<Vec<Screen>>>,
    /// Those asked for before the loop runs, in their order. `None` from then on.
    early: RefCell<Option<Vec<Rc<EarlyWindow>>>>,
    later: RefCell<VecDeque<Later>>,
    exit: Cell<Option<i32>>,
    clipboard: Rc<MacClipboard>,
    selection: Rc<MacClipboard>,
    clipboard_count: Cell<isize>,
    next_id: Cell<u64>,
    /// Whether the app looked dark when it last heard about it.
    dark: Cell<bool>,
    icons: Arc<icons::Icons>,
    watches: RefCell<Option<(LookWatch, [Notified; 2])>>,
    /// Popups that hold the keyboard, each opened from the one before.
    grabs: RefCell<Vec<Rc<MacWindow>>>,
    /// Presses outside of them.
    presses: RefCell<Vec<Monitor>>,
    /// The press closed popups and went no further. Neither may its release.
    swallowed: Cell<bool>,
    /// The pointer's moves, while a window takes input in a part of it only.
    pointer: RefCell<Vec<Monitor>>,
    trays: RefCell<HashMap<u64, Tray>>,
    /// Icons asked for during the start, which the first window doesn't wait for. `None` once it is over.
    early_trays: RefCell<Option<BTreeMap<u64, TrayIcon>>>,
    /// The menu that shows, or was the last to. Its choice may arrive after it closed.
    menu: RefCell<Option<Rc<Menu>>>,
    /// What was asked for and isn't there, said once each.
    said: RefCell<BTreeSet<String>>,
}

scoped_tls::scoped_thread_local! {
    /// The loop, while one of its callbacks runs. Windows can only be made then.
    static LOOP: ActiveEventLoop
}

thread_local! {
    /// For the quit handler, which takes a bare function.
    static CURRENT: RefCell<Weak<RunePlatform>> = const { RefCell::new(Weak::new()) };
}

impl RunePlatform {
    pub fn new() -> Rc<Self> {
        let draw = Offscreen::default();
        // While AppKit starts and the config loads.
        draw.warm_up();
        let dark = system::dark_ahead();
        draw.set_dark(dark);
        let clipboard = Rc::new(MacClipboard::general());
        Rc::new_cyclic(|me| Self {
            me: me.clone(),
            draw,
            wake: Arc::default(),
            windows: RefCell::default(),
            screens: RefCell::default(),
            early: RefCell::new(Some(Vec::new())),
            later: RefCell::default(),
            exit: Cell::new(None),
            clipboard_count: Cell::new(clipboard.change_count()),
            clipboard,
            selection: Rc::new(MacClipboard::private()),
            next_id: Cell::new(1),
            dark: Cell::new(dark),
            icons: Arc::new(icons::Icons::new(dark)),
            watches: RefCell::default(),
            grabs: RefCell::default(),
            presses: RefCell::default(),
            swallowed: Cell::new(false),
            pointer: RefCell::default(),
            trays: RefCell::default(),
            early_trays: RefCell::new(Some(BTreeMap::new())),
            menu: RefCell::default(),
            said: RefCell::default(),
        })
    }

    /// Sets, replaces or removes what `TextureSource::External(id)` draws. The windows that show it repaint.
    pub fn set_external(&self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.draw.set_external(id, frame)?;
        self.external_changed(id);
        Ok(())
    }

    fn external_changed(&self, id: u64) {
        self.windows.borrow().values().for_each(|w| w.external_changed(id));
    }

    /// The size in pixels of what a window shows, and whether it is covered. For tests.
    #[doc(hidden)]
    pub fn picture(&self, id: u64) -> Option<((u32, u32), bool)> {
        self.window(id).map(|w| w.picture())
    }

    fn window(&self, id: u64) -> Option<Rc<MacWindow>> {
        self.windows.borrow().values().find(|w| w.id() == id).cloned()
    }

    /// The first windows are up.
    fn started(&self) {
        system::come_forward();
        let early = self.early_trays.take();
        early.into_iter().flatten().for_each(|(id, icon)| self.tray(id, Some(icon)));
    }

    /// The loop runs: makes the windows asked for until now.
    fn up(&self) {
        // A change until now went unheard.
        self.screens.take();
        self.look_changed();
        self.early.take().into_iter().flatten().for_each(|w| w.arrive(self));
    }

    /// AppKit isn't there yet, and whoever asks for it waits.
    fn is_early(&self) -> bool {
        self.early.borrow().is_some()
    }

    fn make(&self, id: u64, spec: &WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<MacWindow>, String> {
        let window = self
            .with_loop(|l| MacWindow::open(self.me.clone(), l, id, spec, handler))
            .ok_or("windows open once the event loop runs")??;
        self.windows.borrow_mut().insert(window.rune_id(), window.clone());
        Ok(window)
    }

    fn look_changed(&self) {
        let now = system::dark_mode();
        if self.dark.replace(now) != now {
            self.draw.set_dark(now);
            self.icons.set_dark(now);
            self.later(Later::App(AppEvent::ColorSchemeChanged));
        }
    }

    /// The popup that gets the keys.
    fn grabber(&self) -> Option<Rc<MacWindow>> {
        self.grabs.borrow().last().cloned()
    }

    fn grab(&self, w: &Rc<MacWindow>) {
        self.grabs.borrow_mut().push(w.clone());
        let mut presses = self.presses.borrow_mut();
        if presses.is_empty() {
            use NSEventMask as M;
            let down = M::LeftMouseDown | M::RightMouseDown | M::OtherMouseDown;
            let (here, there) = (self.me.clone(), self.me.clone());
            presses.extend(Monitor::local(down, move |e| {
                // Those on a window's content arrive there. A titlebar has to be watched.
                let content = MainThreadMarker::new().and_then(|m| e.window(m)).map(|w| w.contentLayoutRect());
                if content.is_none_or(|r| !NSPointInRect(e.locationInWindow(), r))
                    && let Some(p) = here.upgrade()
                {
                    p.dismiss(None);
                }
                true
            }));
            presses.extend(Monitor::global(down, move || {
                if let Some(p) = there.upgrade() {
                    p.dismiss(None);
                }
            }));
        }
    }

    /// Whether the window had a grab.
    fn ungrab(&self, w: &MacWindow) -> bool {
        let mut grabs = self.grabs.borrow_mut();
        let before = grabs.len();
        grabs.retain(|g| g.id() != w.id());
        if grabs.is_empty() {
            self.presses.borrow_mut().clear();
        }
        grabs.len() != before
    }

    /// Asks the popups with a grab to close, but for those that `at` belongs to. Whether there were any.
    fn dismiss(&self, at: Option<Rc<MacWindow>>) -> bool {
        let grabs = self.grabs.borrow();
        let mut keep = 0;
        let mut at = at;
        while let Some(w) = at {
            let place = grabs.iter().position(|g| g.id() == w.id());
            if let Some(i) = place {
                keep = i + 1;
                break;
            }
            at = w.popup_parent();
        }
        grabs[keep..].iter().rev().for_each(|g| g.later(WindowEvent::CloseRequested));
        grabs.len() > keep
    }

    /// Whether a press in a window's content did nothing but close popups, as under Qt.
    fn swallows_press(&self, at: &MacWindow) -> bool {
        let swallow = self.dismiss(self.window(at.id()));
        self.swallowed.set(swallow);
        swallow
    }

    /// Watches the pointer for as long as a window lets clicks through in places.
    fn watch_pointer(&self) {
        let wanted = self.windows.borrow().values().any(|w| w.has_holes());
        let mut pointer = self.pointer.borrow_mut();
        if !wanted {
            pointer.clear();
        } else if pointer.is_empty() {
            let check = |me: &Weak<Self>| {
                if let Some(p) = me.upgrade() {
                    let windows: Vec<_> = p.windows.borrow().values().filter(|w| w.has_holes()).cloned().collect();
                    windows.iter().for_each(|w| w.check_region());
                }
            };
            let (here, there) = (self.me.clone(), self.me.clone());
            let mask = NSEventMask::MouseMoved | NSEventMask::LeftMouseUp;
            pointer.extend(Monitor::local(mask, move |_| {
                check(&here);
                true
            }));
            pointer.extend(Monitor::global(mask, move || check(&there)));
        }
    }

    fn later(&self, what: Later) {
        self.later.borrow_mut().push_back(what);
        self.wake.wake();
    }

    fn missing(&self, what: &str) {
        self.complain(&format!("{what} isn't there yet on macOS"));
    }

    fn complain(&self, what: &str) {
        if self.said.borrow_mut().insert(what.into()) {
            eprintln!("dux-rune: {what}");
        }
    }

    fn with_loop<R>(&self, f: impl FnOnce(&ActiveEventLoop) -> R) -> Option<R> {
        LOOP.is_set().then(|| LOOP.with(f))
    }
    fn run_loop(self: &Rc<Self>, app: Box<dyn App>) {
        let events = match EventLoop::<Wake>::with_user_event()
            .with_default_menu(false)
            // As Qt, whose windows are up before AppKit is done with the rest of its start.
            .with_init_before_finish_launching(true)
            .build()
        {
            Ok(e) => e,
            Err(e) => {
                eprintln!("dux-rune: no event loop: {e}");
                return self.exit.set(Some(1));
            }
        };
        *self.wake.proxy.lock().unwrap_or_else(|e| e.into_inner()) = Some(events.create_proxy());
        CURRENT.set(self.me.clone());
        let me = self.me.clone();
        set_reopen_handler(Some(Box::new(move |_| {
            if let Some(p) = me.upgrade() {
                p.later(Later::App(AppEvent::Reopen));
            }
            true
        })));
        set_should_terminate_handler(Some(ask_to_quit));
        set_standard_menu_action_handler(Some(chosen_in_menu));

        let mut _opened = None;
        if let Some(mtm) = MainThreadMarker::new() {
            let me = self.me.clone();
            _opened = Some(open::Opened::new(mtm, move |urls| {
                if let Some(p) = me.upgrade() {
                    p.later(Later::App(AppEvent::OpenUrls(urls)));
                }
            }));
            let (look, screens) = (self.me.clone(), self.me.clone());
            let look = LookWatch::new(mtm, move || {
                if let Some(p) = look.upgrade() {
                    p.look_changed();
                }
            });
            let screens = Notified::new(mtm, ffi::screens_changed(), move || {
                if let Some(p) = screens.upgrade() {
                    p.screens.take();
                    p.later(Later::App(AppEvent::ScreensChanged));
                }
            });
            let hints = self.me.clone();
            let hints = Notified::display_options(mtm, move || {
                if let Some(p) = hints.upgrade() {
                    p.later(Later::App(AppEvent::HintsChanged));
                }
            });
            *self.watches.borrow_mut() = Some((look, [screens, hints]));
        }

        let mut run = Loop {
            platform: self.clone(),
            state: ApplicationState::Inactive,
            app,
            started: false,
            busy: true,
            moved: false,
            budget: crate::budget::Budget::default(),
            timed: false,
        };
        if let Err(e) = events.run_app(&mut run) {
            eprintln!("dux-rune: the event loop failed: {e}");
            self.exit.set(self.exit.get().or(Some(1)));
        }
    }
}

impl Platform for RunePlatform {
    fn rest(&self) {
        self.draw.rest();
    }

    fn video_surface(&self) -> Option<Rc<dyn dux_scene::VideoSurface>> {
        let id = self.next_id.replace(self.next_id.get() + 1);
        Some(Rc::new(video::Video::new(id, self.me.clone())))
    }

    fn style_hints(&self) -> dux_scene::StyleHints {
        let interval = NSEvent::keyRepeatInterval();
        let asks = NSWorkspace::sharedWorkspace();
        dux_scene::StyleHints {
            keyboard_repeat_hz: (interval > 0.).then(|| interval.recip()),
            // What Qt has on macOS.
            press_and_hold_ms: Some(725),
            keyboard_input_ms: Some(500),
            password_character: Some('•'),
            drag_distance: Some(crate::DRAG_DISTANCE),
            menu_shortcuts: Some(false),
            menu_wraps: Some(false),
            less_motion: Some(asks.accessibilityDisplayShouldReduceMotion()),
            more_contrast: Some(asks.accessibilityDisplayShouldIncreaseContrast()),
            tab_to_all: if self.is_early() {
                Some(system::full_keyboard_ahead())
            } else {
                system::app().map(|app| app.isFullKeyboardAccessEnabled())
            },
            ..Default::default()
        }
    }

    fn application_font(&self) -> dux_scene::FontSpec {
        let font = NSFont::systemFontOfSize(NSFont::systemFontSize());
        dux_scene::FontSpec {
            families: font.familyName().map(|name| Rc::from(name.to_string())).into_iter().collect(),
            pixel_size: font.pointSize() as f32,
            ..Default::default()
        }
    }

    fn logical_dpi(&self) -> f64 {
        72.0
    }

    fn application_state(&self) -> ApplicationState {
        // Asking would make it.
        if self.is_early() {
            return ApplicationState::Inactive;
        }
        match system::app() {
            Some(app) if app.isHidden() => ApplicationState::Hidden,
            Some(app) if app.isActive() => ApplicationState::Active,
            _ => ApplicationState::Inactive,
        }
    }

    fn plugin_name(&self) -> &'static str {
        "cocoa"
    }

    fn supports_multiple_windows(&self) -> bool {
        true
    }

    fn run(self: Rc<Self>, mut app: Box<dyn App>) -> i32 {
        // Ahead of AppKit, which has more ready by the time this is done.
        app.start();
        if self.exit.get().is_none() {
            self.run_loop(app);
        }
        self.early.take();
        self.watches.take();
        self.trays.take();
        self.pointer.take();
        self.presses.take();
        self.grabs.take();
        self.windows.borrow_mut().clear();
        self.later.borrow_mut().clear();
        self.draw.cool_down();
        self.exit.get().unwrap_or(0)
    }

    fn exit(&self, code: i32) {
        self.exit.set(Some(code));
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
        let Some(mtm) = MainThreadMarker::new() else { return Vec::new() };
        let all = || NSScreen::screens(mtm).iter().map(|s| screen(mtm, &s)).collect();
        self.screens.borrow_mut().get_or_insert_with(all).clone()
    }

    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        window::possible(&spec)?;
        if self.is_early() {
            let window = EarlyWindow::new(id, spec, handler, self.window_scale(None));
            self.early.borrow_mut().iter_mut().for_each(|all| all.push(window.clone()));
            return Ok(window);
        }
        Ok(self.make(id, &spec, handler)?)
    }

    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        match kind {
            ClipboardKind::Clipboard => self.clipboard.clone(),
            ClipboardKind::Selection => self.selection.clone(),
        }
    }

    fn dark_mode(&self) -> Option<bool> {
        Some(if self.is_early() { self.dark.get() } else { system::dark_mode() })
    }

    fn theme_icons(&self) -> Option<Arc<dyn ThemeIcons>> {
        // Qt has them from its own theme only.
        crate::text::qt_themed().then(|| self.icons.clone() as _)
    }

    fn double_click_ms(&self) -> u32 {
        system::double_click_ms()
    }

    fn open_url(&self, url: &str) -> bool {
        system::open_url(url)
    }

    fn beep(&self) {
        system::beep();
    }

    /// A macOS program's identity is its bundle's.
    fn set_app_id(&self, _: &str) {}

    fn file_dialog(&self, spec: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        let Some(mtm) = MainThreadMarker::new() else { return done(None) };
        let on = spec.parent.as_ref().and_then(|w| self.window(w.id())).and_then(|w| w.ns()).filter(|w| w.isVisible());
        let (me, link, asked) = (self.me.clone(), spec.link.clone(), self.me.clone());
        let picked = move |n| {
            if let Some(p) = asked.upgrade() {
                p.later(Later::Filter(link.clone(), n));
            }
        };
        dialog::open(mtm, &spec, on.as_deref(), picked, move |files| {
            if let Some(p) = me.upgrade() {
                p.later(Later::Files(done, files));
            }
        });
    }

    fn tray(&self, id: u64, icon: Option<TrayIcon>) {
        if let Some(early) = &mut *self.early_trays.borrow_mut() {
            match icon {
                Some(icon) => drop(early.insert(id, icon)),
                None => drop(early.remove(&id)),
            }
            return;
        }
        let (Some(icon), Some(mtm)) = (icon, MainThreadMarker::new()) else {
            let gone = self.trays.borrow_mut().remove(&id);
            drop(gone);
            return;
        };
        let (clicked, chosen) = (self.me.clone(), self.me.clone());
        let mut trays = self.trays.borrow_mut();
        let tray = trays.entry(id).or_insert_with(|| {
            Tray::new(mtm, move |event| {
                if let Some(p) = clicked.upgrade() {
                    p.later(Later::App(AppEvent::Tray { id, event }));
                }
            })
        });
        tray.update(mtm, &icon, move |item| {
            if let Some(p) = chosen.upgrade() {
                p.later(Later::App(AppEvent::Menu { id, item: Some(item) }));
            }
        });
    }

    fn popup_menu(&self, id: u64, items: Vec<MenuItem>, at: MenuPlace) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let answer = move |me: &Weak<Self>, item| {
            if let Some(p) = me.upgrade() {
                p.later(Later::App(AppEvent::Menu { id, item }));
            }
        };
        let me = self.me.clone();
        let menu = Rc::new(Menu::new(mtm, &items, move |item| answer(&me, Some(item))));
        *self.menu.borrow_mut() = Some(menu.clone());
        let view = match &at {
            // In the window with the keyboard, so that it is found there by assistive technology.
            MenuPlace::Pointer => system::app()
                .and_then(|a| a.keyWindow())
                .and_then(|k| self.windows.borrow().values().find(|w| w.ns().as_ref() == Some(&k))?.view())
                .map(|v| (v, None)),
            MenuPlace::Window { window, at } => self
                .window(window.id())
                .and_then(|w| w.view())
                .map(|v| (v, Some(NSPoint::new(at.x * system::zoom(), at.y * system::zoom())))),
        };
        let me = self.me.clone();
        // The menu has a loop of its own until it closes. Run from here, it would keep every window from drawing.
        ffi::soon(mtm, move || {
            let (view, at) = match &view {
                Some((v, Some(at))) => (Some(&**v), *at),
                Some((v, None)) => {
                    let at = v.window().map(|w| w.convertPointFromScreen(NSEvent::mouseLocation()));
                    (Some(&**v), v.convertPoint_fromView(at.unwrap_or_default(), None))
                }
                None => (None, NSEvent::mouseLocation()),
            };
            if !menu.native.popUpMenuPositioningItem_atLocation_inView(None, at, view) {
                answer(&me, None);
            }
        });
        self.wake.wake();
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

fn ask_to_quit() -> usize {
    CURRENT.with_borrow(|p| {
        if let Some(p) = p.upgrade() {
            p.later(Later::App(AppEvent::QuitRequested));
        }
    });
    // `NSTerminateCancel`: the app exits by itself when it agrees.
    0
}

/// An item of the menu bar that stands for a key: the app gets the key, as it would without a menu.
fn chosen_in_menu(view: &rune_objc::app_kit::NSView, action: rune_objc::Sel) {
    let Some(p) = CURRENT.with_borrow(Weak::upgrade) else { return };
    let window = p.windows.borrow().values().find(|w| w.view().is_some_and(|v| ffi::same_view(&v, view))).cloned();
    let Some(w) = window else { return };
    let event = system::app().and_then(|a| a.currentEvent()).filter(|e| e.r#type() == NSEventType::KeyDown);
    if let (Some(event), Some(view)) = (event, w.view()) {
        return view.keyDown(&event);
    }
    if let Some((key, modifiers)) = menu::key_of(&action.name().to_string_lossy()) {
        w.press_later(key, modifiers);
    }
}

fn screen(mtm: MainThreadMarker, s: &NSScreen) -> Screen {
    let (id, zoom) = (system::display(s).unwrap_or_default(), system::zoom());
    let unzoomed = |r| system::times(r, 1.0 / zoom);
    let geometry = {
        let r = CGDisplayBounds(id);
        unzoomed(Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height))
    };
    let mm = CGDisplayScreenSize(id);
    let serial = CGDisplaySerialNumber(id);
    // Zero for displays without a fixed rate.
    let hz = CGDisplayMode::refresh_rate(CGDisplayCopyDisplayMode(id).as_deref());
    Screen {
        id: u64::from(id),
        name: s.localizedName().to_string(),
        manufacturer: String::new(),
        model: String::new(),
        serial: if serial == 0 { String::new() } else { serial.to_string() },
        geometry,
        available: unzoomed(system::from_ns(system::main_height(mtm), s.visibleFrame())),
        scale: s.backingScaleFactor() * zoom,
        physical_mm: Size::new(mm.width, mm.height),
        refresh_hz: if hz > 0.0 { hz } else { s.maximumFramesPerSecond() as f64 },
        // `Qt.LandscapeOrientation` or `Qt.PortraitOrientation`, by shape as Qt has it on macOS.
        orientation: if geometry.w >= geometry.h { 2 } else { 1 },
    }
}

/// Asks other processes for what the main thread would wait for: the window server, and the one that keeps the
/// settings. On any thread.
pub(crate) fn connect_ahead() {
    // The settings come first there, then the font.
    let settings = || {
        system::dark_ahead();
        NSFont::systemFontOfSize(NSFont::systemFontSize());
    };
    // Without a thread the main one does it.
    _ = std::thread::Builder::new().name("settings".into()).spawn(settings);
    // The first question makes the connection.
    _ = CGDisplayCopyDisplayMode(CGMainDisplayID());
}

/// When a turn of the loop is due: half a refresh at 60 Hz. On a Mac that is otherwise idle, a frame that takes longer
/// than others would be over before the scheduler has moved the thread to a fast core and raised its clock: switching a
/// view took three times as long as on a busy one. No quality of service or activity changes that, a deadline does.
const DUE: Duration = Duration::from_millis(8);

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
    /// Turns count as work with a deadline, as the first windows are up.
    timed: bool,
}

impl Loop {
    /// Lends the loop to the platform for as long as `f` runs.
    fn enter(&mut self, l: &ActiveEventLoop, f: impl FnOnce(&mut Self)) {
        if self.timed {
            work_interval::begin(DUE);
        }
        LOOP.set(l, || f(self));
        if self.platform.exit.get().is_some() {
            l.exit();
        }
    }

    fn drain(&mut self) {
        // Handling one may queue more. Those run in the same turn.
        while let Some(next) = { self.platform.later.borrow_mut().pop_front() } {
            self.busy = true;
            match next {
                Later::App(e) => self.app.event(e),
                Later::Show(w) => w.show_now(),
                Later::Files(done, files) => done(files),
                Later::Filter(link, n) => link.filter_picked(n),
                Later::Input(w, InputEvent::Key(e)) => w.key(e),
                Later::Input(w, e) => {
                    let is_over = matches!(e, InputEvent::Drop(DropEvent::Enter { .. } | DropEvent::Move { .. }));
                    let takes = w.handler.input(e) && is_over;
                    w.drop_action.set(if takes { w.handler.drop_action() } else { 0 });
                }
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
}

impl ApplicationHandler<Wake> for Loop {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        self.busy |= matches!(cause, StartCause::ResumeTimeReached { .. });
    }

    fn resumed(&mut self, l: &ActiveEventLoop) {
        if !std::mem::replace(&mut self.started, true) {
            // As in Qt. In full screen the app's second window would be a tab of the first.
            l.set_allows_automatic_window_tabbing(false);
            self.enter(l, |s| {
                s.platform.up();
                s.drain();
            });
            // All after the first windows, which they would hold up.
            self.timed = true;
            work_interval::warm();
            if let Some(mtm) = MainThreadMarker::new() {
                let p = self.platform.me.clone();
                ffi::soon(mtm, move || {
                    menu::main_menu(mtm);
                    if let Some(p) = p.upgrade() {
                        p.started();
                    }
                });
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, Wake: Wake) {
        self.busy = true;
    }

    fn window_event(&mut self, l: &ActiveEventLoop, id: WindowId, event: RuneEvent) {
        let Some(w) = ({ self.platform.windows.borrow().get(&id).cloned() }) else { return };
        self.enter(l, |s| {
            s.busy = true;
            if matches!(event, RuneEvent::ThemeChanged(_)) {
                s.platform.look_changed();
            }
            if matches!(event, RuneEvent::Focused(true)) {
                // The pasteboard has no notification: others write to it while we are in the background.
                let count = s.platform.clipboard.change_count();
                if s.platform.clipboard_count.replace(count) != count {
                    s.app.event(AppEvent::ClipboardChanged);
                }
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
        let mut retry = None;
        self.enter(l, |s| {
            s.drain();
            // App activation can change without any window taking focus.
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
            // What only fills the time that is left would make every turn look late, and a fast core costs more.
            work_interval::finish();
            retry = s.budget.spare(&mut *s.app, &mut s.busy, |now| {
                let windows = s.platform.windows.borrow();
                windows.values().filter_map(|w| w.refresh_grid()).min_by_key(|g| g.next(now))
            });
        });
        let windows = self.platform.windows.borrow();
        let still = windows.values().filter_map(|w| w.rest()).min();
        if still.is_some() {
            self.moved = true;
        } else if std::mem::take(&mut self.moved) {
            self.platform.draw.rest();
        }
        l.set_control_flow(match self.app.deadline().into_iter().chain(still).chain(retry).min() {
            _ if self.busy => ControlFlow::Poll,
            Some(d) => ControlFlow::WaitUntil(d),
            None => ControlFlow::Wait,
        });
    }
}
