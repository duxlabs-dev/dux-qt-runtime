//! A window: its surface, when it draws, and its input.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_scene::{
    AccessTree, CursorShape, DragSpec, DropEvent, Frame, ImeEvent, ImeState, InputEvent, KeyEvent, LayerSpec, Point,
    PopupAnchor, Rect, ScrollPhase, Size, TouchPhase, Window, WindowEvent, WindowHandler, WindowRole, WindowSpec,
    WindowState,
};
use rune_gpu as gpu;
use rune_window::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use rune_window::event::{Ime, MouseScrollDelta, Touch, WindowEvent as RuneEvent};
use rune_window::event_loop::ActiveEventLoop;
use rune_window::keyboard::ModifiersState;
use rune_window::monitor::MonitorHandle;
use rune_window::platform::windows::{
    HWND, MonitorHandleExtWindows, Win32Next, Win32ResizeModalHook, WindowAttributesExtWindows, WindowExtWindows,
};
use rune_window::window::{Window as RuneWindow, WindowAttributes, WindowId, WindowLevel};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_CLIPBOARDUPDATE, WM_DISPLAYCHANGE, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE,
    WM_SETTINGCHANGE,
};

use super::{Later, RunePlatform, Units, ffi, geometry, keys, screen_id};
use crate::budget::REFRESH;
use crate::gpu::FORMAT;
use crate::headless::layer_geometry;
use crate::native_window::{self, FRAMELESS, NO_FOCUS, STAYS_ON_TOP, first_size};
use crate::popup;
use crate::render::{Kept, Region};
use crate::zoom::zoom;

/// `Qt.WindowType_Mask`, and the types in it that the taskbar leaves out: tools, tooltips and popups.
const TYPE: u32 = 0xff;
const ASIDE: [u32; 3] = [0xb, 0xd, 0x9];

/// How long a window shows the same picture before what nothing on show needs is let go of.
const STILL: Duration = Duration::from_secs(2);

struct Surface {
    // Ahead of the window it draws into, to go first.
    raw: gpu::Surface<'static>,
    config: gpu::SurfaceConfiguration,
    configured: bool,
    kept: Kept,
    /// `Offscreen::times_lost` when it was made.
    made: u64,
}

struct Popup {
    parent: Weak<Win>,
    anchor: Cell<PopupAnchor>,
    /// Before the screen's edge took anything of it.
    wanted: Cell<Size>,
    grab: bool,
}

/// A window that keeps to the edges of the screen's free area, above the others and without the keyboard.
struct Edge {
    layer: RefCell<LayerSpec>,
    wanted: Cell<Size>,
}

pub(crate) struct Win {
    id: u64,
    platform: Weak<RunePlatform>,
    pub handler: Rc<dyn WindowHandler>,
    surface: RefCell<Option<Surface>>,
    /// When it has been [`STILL`] since the last frame.
    rests: Cell<Option<Instant>>,
    /// Hears of drags over the window, for as long as it is there.
    target: RefCell<Option<ffi::Target>>,
    /// What the last of them asked, and the `Qt.DropAction` it got.
    over: Cell<((i32, i32), u32, u32)>,
    action: Cell<u32>,
    /// Dropped after the surface, on close.
    window: RefCell<Option<Arc<RuneWindow>>>,
    rune_id: WindowId,
    /// Of the monitor it is on.
    refresh: Cell<Duration>,
    drawn: Cell<Option<Instant>>,
    /// A picture is wanted, but not before this.
    due: Cell<Option<Instant>>,
    /// The handler wants to be asked for a frame.
    wanted: Cell<bool>,
    /// The last frame, for redraws the system asks for.
    last: RefCell<Option<Frame>>,
    /// The external textures it shows. One of them changed if `repaint` is set.
    external: RefCell<BTreeSet<u64>>,
    repaint: Cell<bool>,
    transparent: bool,
    /// It should be on the screen, where it is once `shown`.
    asked: Cell<bool>,
    shown: Cell<bool>,
    scale: Cell<f64>,
    size: Cell<Size>,
    state: Cell<WindowState>,
    screen: Cell<Option<u64>>,
    pointer: Cell<Point>,
    held: Cell<ModifiersState>,
    popup: Option<Popup>,
    edge: Option<Edge>,
    ime: RefCell<Option<ImeState>>,
    /// An input method is composing.
    marked: Cell<bool>,
    /// Where it takes input, if not everywhere.
    region: RefCell<Option<Vec<Rect>>>,
}

impl std::fmt::Debug for Win {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Win").field("id", &self.id).field("size", &self.size.get()).finish_non_exhaustive()
    }
}

impl Win {
    pub fn open(
        platform: Weak<RunePlatform>,
        l: &ActiveEventLoop,
        id: u64,
        spec: &WindowSpec,
        handler: Rc<dyn WindowHandler>,
    ) -> Result<Rc<Self>, String> {
        let p = platform.upgrade().ok_or("the platform is gone")?;
        let (popup, owner) = match &spec.role {
            WindowRole::Toplevel { parent } => (None, parent.as_ref().and_then(|w| p.window(w.id()))),
            WindowRole::Popup { parent, anchor, grab } => {
                let parent = p.window(parent.id()).ok_or("the popup's parent is closed")?;
                let popup = Popup {
                    parent: Rc::downgrade(&parent),
                    anchor: Cell::new(*anchor),
                    wanted: Cell::new(spec.size),
                    grab: *grab,
                };
                (Some(popup), Some(parent))
            }
            WindowRole::Layer(_) => (None, None),
            WindowRole::Lock { .. } => return Err("Windows has no lock windows".into()),
        };
        let size = first_size(spec);
        let edge = match &spec.role {
            WindowRole::Layer(layer) => Some(Edge { layer: RefCell::new(layer.clone()), wanted: Cell::new(size) }),
            _ => None,
        };
        let apart = popup.is_some() || edge.is_some();
        let quiet = apart || spec.flags & NO_FOCUS != 0;
        let aside = apart || ASIDE.contains(&(spec.flags & TYPE));
        let mut a = WindowAttributes::default()
            .with_title(spec.title.clone())
            .with_inner_size(points(size))
            .with_transparent(spec.transparent)
            // Without its own bitmap the desktop shows through where the picture is clear.
            .with_no_redirection_bitmap(spec.transparent)
            .with_decorations(spec.decorations && spec.flags & FRAMELESS == 0 && !apart)
            .with_skip_taskbar(aside)
            .with_active(!quiet)
            .with_visible(false);
        if spec.min.w > 0.0 || spec.min.h > 0.0 {
            a = a.with_min_inner_size(points(spec.min));
        }
        if spec.max.w.is_finite() || spec.max.h.is_finite() {
            a = a.with_max_inner_size(points(finite(spec.max)));
        }
        if fixed(spec.min, spec.max) {
            a = a.with_resizable(false);
        }
        if apart || spec.flags & STAYS_ON_TOP != 0 {
            a = a.with_window_level(WindowLevel::AlwaysOnTop);
        }
        if let Some(owner) = owner.as_ref().and_then(|o| o.hwnd()) {
            a = a.with_owner_window(owner);
        }
        let window = Arc::new(l.create_window(a).map_err(|e| format!("no window: {e}"))?);
        window.set_no_activate(quiet);
        window.set_tool_window(aside);
        let surface = make_surface(&p, &window, spec.transparent)?;
        let scale = window.scale_factor() * zoom();
        let monitor = window.current_monitor();
        let me = Rc::new(Self {
            id,
            platform,
            handler,
            surface: RefCell::new(Some(surface)),
            rests: Cell::default(),
            rune_id: window.id(),
            refresh: Cell::new(refresh_of(monitor.as_ref())),
            drawn: Cell::default(),
            due: Cell::default(),
            wanted: Cell::new(true),
            last: RefCell::default(),
            external: RefCell::default(),
            repaint: Cell::new(false),
            transparent: spec.transparent,
            asked: Cell::new(false),
            shown: Cell::new(false),
            scale: Cell::new(scale),
            size: Cell::new(to_logical(window.inner_size(), scale)),
            state: Cell::default(),
            screen: Cell::new(monitor.as_ref().map(screen_id)),
            pointer: Cell::default(),
            held: Cell::new(ModifiersState::empty()),
            popup,
            edge,
            ime: RefCell::default(),
            marked: Cell::new(false),
            region: RefCell::default(),
            target: RefCell::default(),
            over: Cell::default(),
            action: Cell::default(),
            window: RefCell::new(Some(window)),
        });
        me.with(|w| w.set_win32_resize_modal_hook(Some(Rc::new(Watch(me.platform.clone())))));
        if let Some(h) = me.hwnd() {
            ffi::watch_clipboard(h);
            me.take_drops(h, &p);
        }
        me.center(spec, owner.as_deref(), l);
        me.to_edge();
        if spec.state != WindowState::Normal {
            me.set_state(spec.state);
        }
        Ok(me)
    }

    fn take_drops(self: &Rc<Self>, window: HWND, p: &RunePlatform) {
        let me = Rc::downgrade(self);
        match ffi::Target::new(window, super::clip::knows, move |what| me.upgrade().map_or(0, |w| w.asked(what))) {
            Ok(t) => *self.target.borrow_mut() = Some(t),
            Err(e) => p.complain(&format!("windows take no drags: {e}")),
        }
    }

    /// Handlers are never called from here, so an answer counts from the next question on, which Windows asks many
    /// times a second.
    fn asked(self: &Rc<Self>, what: ffi::Over) -> u32 {
        let place = |(x, y): (i32, i32)| {
            let (c, k) = (self.content().unwrap_or_default(), self.scale());
            Point::new((f64::from(x) - c.x) / k, (f64::from(y) - c.y) / k)
        };
        let later = |e| {
            if let Some(p) = self.platform.upgrade() {
                p.later(Later::Drop(self.clone(), e));
            }
        };
        let action = self.action.get();
        match what {
            ffi::Over::Enter { at, formats, actions } => {
                self.action.set(0);
                self.over.set((at, actions, 0));
                later(DropEvent::Enter { pos: place(at), formats: super::clip::mimes(formats), actions });
                return 0;
            }
            // With other keys the answer may be another.
            ffi::Over::Move { at, actions, keys } => {
                if self.over.replace((at, actions, keys)) != (at, actions, keys) {
                    later(DropEvent::Move { pos: place(at), actions });
                }
            }
            ffi::Over::Drop { at, actions, data } if action & actions != 0 => {
                let (pos, data) = (place(at), super::clip::data(data));
                later(DropEvent::Drop { pos, data, action: action & actions });
            }
            ffi::Over::Leave | ffi::Over::Drop { .. } => later(DropEvent::Leave),
        }
        action
    }

    pub fn dropped(&self, e: DropEvent) {
        self.handler.input(InputEvent::Drop(e));
        self.action.set(self.handler.drop_action());
    }

    pub fn rune_id(&self) -> WindowId {
        self.rune_id
    }

    fn with<R>(&self, f: impl FnOnce(&RuneWindow) -> R) -> Option<R> {
        let w = self.window.borrow().clone();
        w.map(|w| f(&w))
    }

    pub fn hwnd(&self) -> Option<HWND> {
        self.with(|w| w.win32_hwnd()).flatten()
    }

    /// The window that has the keyboard while a chain of popups that ends here holds it.
    fn host(&self) -> Option<Rc<Self>> {
        let mut at = self.popup.as_ref()?.parent.upgrade()?;
        while let Some(p) = &at.popup {
            at = p.parent.upgrade()?;
        }
        Some(at)
    }

    pub fn popup_parent(&self) -> Option<Rc<Self>> {
        self.popup.as_ref()?.parent.upgrade()
    }

    fn units(&self) -> Option<Units> {
        self.with(|w| w.current_monitor()).flatten().map(|m| Units::of(&m))
    }

    /// The window's content, in pixels of the desktop.
    fn content(&self) -> Option<Rect> {
        self.with(|w| {
            let (p, s) = (w.inner_position().ok()?, w.inner_size());
            Some(Rect::new(p.x.into(), p.y.into(), s.width.into(), s.height.into()))
        })
        .flatten()
    }

    /// The pixel of the desktop where a point of the content is.
    pub fn on_desktop(&self, at: Point) -> Option<(i32, i32)> {
        let (content, k) = (self.content()?, self.scale());
        Some(((content.x + at.x * k).round() as i32, (content.y + at.y * k).round() as i32))
    }

    /// Moves the window so that its content starts at this pixel.
    fn move_content(&self, to: Point) {
        let Some((h, content)) = self.hwnd().zip(self.content()) else { return };
        if let Some(f) = ffi::frame(h) {
            ffi::set_frame(h, Rect::new(f.x + to.x - content.x, f.y + to.y - content.y, f.w, f.h));
        }
    }

    /// Puts a new window's content in the middle of its parent's or of the screen's free area, on the pixels Qt picks.
    fn center(&self, spec: &WindowSpec, parent: Option<&Self>, l: &ActiveEventLoop) {
        if self.popup.is_some() {
            return;
        }
        let within = parent.and_then(Self::content).or_else(|| {
            let asked = spec.screen.and_then(|id| l.available_monitors().find(|m| screen_id(m) == id));
            let m = asked.or_else(|| l.primary_monitor())?;
            ffi::work_area(m.hmonitor()).or_else(|| Some(geometry(&m)))
        });
        let middle = |at: f64, room: f64, size: f64| at + ((room - 1.0) / 2.0).floor() - ((size - 1.0) / 2.0).floor();
        if let Some((r, size)) = within.zip(self.content()) {
            self.move_content(Point::new(middle(r.x, r.w, size.w), middle(r.y, r.h, size.h)));
        }
    }

    /// Puts a window that belongs to the screen's edges there.
    fn to_edge(&self) -> Option<()> {
        let edge = self.edge.as_ref()?;
        let m = self.with(|w| w.current_monitor()).flatten()?;
        let units = Units::of(&m);
        let area = units.rect(ffi::work_area(m.hmonitor()).unwrap_or_else(|| geometry(&m)));
        self.put(&units, layer_geometry(&edge.layer.borrow(), area, edge.wanted.get()))
    }

    fn put(&self, units: &Units, r: Rect) -> Option<()> {
        let at = units.pixel(Point::new(r.x.round(), r.y.round()));
        let (w, h) = ((r.w * units.scale).round().max(1.0), (r.h * units.scale).round().max(1.0));
        ffi::set_frame(self.hwnd()?, Rect::new(at.x, at.y, w, h));
        Some(())
    }

    /// Puts a popup next to its parent's anchor.
    fn place(&self) -> Option<()> {
        let popup = self.popup.as_ref()?;
        let parent = popup.parent.upgrade()?;
        let m = parent.with(|w| w.current_monitor()).flatten()?;
        let units = Units::of(&m);
        let screen = units.rect(ffi::work_area(m.hmonitor()).unwrap_or_else(|| geometry(&m)));
        self.put(&units, popup::place(&popup.anchor.get(), parent.position()?, popup.wanted.get(), screen))
    }

    /// Sends the IME's place of the popup that holds the keyboard, or else the window's own.
    pub fn apply_ime(&self) {
        let top = self.platform.upgrade().and_then(|p| p.grabber());
        let holder = top.filter(|t| t.host().is_some_and(|h| h.id == self.id));
        let (state, offset) = match &holder {
            Some(t) => {
                let (at, from) = (t.position().unwrap_or_default(), self.position().unwrap_or_default());
                (t.ime.borrow().clone(), Point::new(at.x - from.x, at.y - from.y))
            }
            None => (self.ime.borrow().clone(), Point::default()),
        };
        self.with(|w| {
            // The field ended what the input method still composes: another has the focus, or its text was set.
            if self.marked.get() && !state.as_ref().is_some_and(|s| s.composing) {
                self.marked.set(false);
                w.set_ime_allowed(false);
            }
            w.set_ime_allowed(state.is_some());
            if let Some(s) = &state {
                let k = zoom();
                let at = LogicalPosition::new((s.caret.x + offset.x) * k, (s.caret.y + offset.y) * k);
                w.set_ime_cursor_area(at, points(Size::new(s.caret.w.max(1.0), s.caret.h)));
            }
        });
    }

    /// The first frame is drawn ahead of the window's appearance, so that it doesn't flash empty.
    pub fn show_now(&self) {
        if !self.asked.get() || self.window.borrow().is_none() || self.shown.get() {
            return;
        }
        // What was asked for since it was made is there, but its event waits. The first frame can't.
        if let Some(now) = self.with(|w| w.inner_size()) {
            self.resized(now);
        }
        if !self.asked.get() {
            return;
        }
        self.shown.set(true);
        self.place();
        self.wanted.set(true);
        self.draw(true);
        if !self.shown.get() {
            return;
        }
        self.with(|w| w.set_visible(true));
        self.handler.event(WindowEvent::Shown);
        if !self.shown.get() {
            return;
        }
        self.pace();
        if let Some(p) = self.platform.upgrade()
            && self.popup.as_ref().is_some_and(|p| p.grab)
            && let Some(me) = p.window(self.id)
        {
            p.grab(&me);
            self.handler.event(WindowEvent::ActiveChanged(true));
        }
    }

    /// Lets go of what a shown window holds.
    fn withdraw(&self) {
        self.with(|w| w.set_visible(false));
        if let Some(p) = self.platform.upgrade()
            && p.ungrab(self)
        {
            self.later(WindowEvent::ActiveChanged(false));
            if let Some(h) = self.host() {
                h.apply_ime();
            }
        }
    }

    pub fn refresh_grid(&self) -> Option<crate::budget::Grid> {
        let refresh = self.refresh.get();
        self.drawn.get().filter(|_| self.shown.get()).map(|seen| crate::budget::Grid { seen, refresh })
    }

    /// Asks Windows for a turn to draw while a frame is wanted. A picture usually waits for the one before it to show,
    /// but not where nobody can see the window, or when the driver doesn't wait. That mustn't go round without end.
    pub fn pace(&self) {
        if !(self.wanted.get() || self.repaint.get()) || !self.shown.get() || self.is_minimized() {
            self.due.set(None);
            return;
        }
        let soonest = self.drawn.get().map(|at| at + self.refresh.get() / 2);
        self.due.set(soonest.filter(|at| *at > Instant::now()));
        if self.due.get().is_some() {
            return;
        }
        // The loop of a menu looks at a message before it takes it, and a request to draw without a region is gone then.
        let held_up = self.platform.upgrade().is_some_and(|p| p.ticks.borrow().is_some());
        match self.hwnd().filter(|_| held_up) {
            Some(h) => ffi::invalidate(h),
            None => _ = self.with(|w| w.request_redraw()),
        }
    }

    /// When it wants to draw, if that isn't yet.
    pub fn next_turn(&self) -> Option<Instant> {
        if self.due.get().is_some_and(|at| at <= Instant::now()) {
            self.pace();
        }
        self.due.get()
    }

    fn is_minimized(&self) -> bool {
        self.with(|w| w.is_minimized()).flatten() == Some(true)
    }

    /// Draws the handler's next frame, or with `again` the last one if there is no new one.
    fn draw(&self, again: bool) {
        let Some(platform) = self.platform.upgrade() else { return };
        platform.draw.notice_loss();
        let lost = platform.draw.times_lost();
        let stale = self.surface.borrow().as_ref().is_some_and(|s| s.made != lost);
        let again = self.repaint.replace(false) || again || stale;
        let mut fresh = None;
        if self.wanted.replace(false) {
            let now = Instant::now();
            fresh = self.handler.frame(self.refresh_grid().map_or(now, |g| g.next(now)));
        }
        if fresh.is_none() && !again {
            return;
        }
        if fresh.is_some() {
            *self.last.borrow_mut() = fresh;
        }
        if stale {
            self.start_over(&platform);
        }
        let last = self.last.borrow();
        let Some(frame) = &*last else { return };
        let mut surface = self.surface.borrow_mut();
        let Some(s) = &mut *surface else { return };
        let drawn = platform.draw.with(|painter| {
            let gpu = painter.gpu.clone();
            let device = &gpu.device;
            if !s.configured {
                s.raw.configure(device, &s.config);
                s.configured = true;
            }
            let size = (s.config.width, s.config.height);
            painter.prepare(frame, self.scale.get(), size);
            painter.compare(&mut s.kept, size, frame.clear);
            self.external.borrow_mut().clone_from(painter.external_used());
            if again {
                s.kept.forget_images();
            }
            if s.kept.is_shown() {
                return Ok(painter.draw(None, |_| {}));
            }
            let mut target = || {
                use gpu::CurrentSurfaceTexture as T;
                match s.raw.get_current_texture() {
                    T::Success(t) => Some(t),
                    // Drawable, but no longer the window's size: fine for this frame.
                    T::Suboptimal(t) => {
                        s.configured = false;
                        Some(t)
                    }
                    T::Timeout | T::Occluded => None,
                    _ => {
                        s.raw.configure(device, &s.config);
                        match s.raw.get_current_texture() {
                            T::Success(t) | T::Suboptimal(t) => Some(t),
                            _ => None,
                        }
                    }
                }
            };
            let Some(target) = target() else {
                painter.draw(None, |_| {});
                return Err(());
            };
            let view = target.texture.create_view(&Default::default());
            let problems = painter.draw(Some((&view, &Region::whole(size))), |_| {});
            s.kept.show();
            self.with(|w| w.pre_present_notify());
            target.present();
            self.rests.set(Some(Instant::now() + STILL));
            if painter.restless() {
                self.repaint.set(true);
            }
            Ok(problems)
        });
        self.drawn.set(Some(Instant::now()));
        match drawn {
            Ok(Ok(problems)) => problems.iter().for_each(|p| platform.complain(p)),
            Ok(Err(())) => self.repaint.set(true),
            Err(e) => {
                platform.complain(&e);
                self.repaint.set(true);
            }
        }
    }

    /// A surface of the GPU that is there now, in place of one whose GPU was lost.
    fn start_over(&self, platform: &Rc<RunePlatform>) {
        let Some(window) = self.window.borrow().clone() else { return };
        // The window takes no second one.
        self.surface.take();
        match make_surface(platform, &window, self.transparent) {
            Ok(s) => *self.surface.borrow_mut() = Some(s),
            Err(e) => platform.complain(&e),
        }
    }

    /// When it has shown the same for a while, until it has.
    pub fn rest(&self) -> Option<Instant> {
        let at = self.rests.get()?;
        if Instant::now() < at {
            return Some(at);
        }
        self.rests.set(None);
        None
    }

    /// Repaints the last frame at the next refresh if it shows the external texture.
    pub fn external_changed(&self, id: u64) {
        if self.external.borrow().contains(&id) {
            self.repaint.set(true);
            self.pace();
        }
    }

    fn resized(&self, to: PhysicalSize<u32>) {
        self.check_state();
        // Minimized.
        if to.width == 0 || to.height == 0 {
            return;
        }
        let size = to_logical(to, self.scale.get());
        let mut other = false;
        if let Some(s) = &mut *self.surface.borrow_mut()
            && (s.config.width, s.config.height) != (to.width, to.height)
        {
            (s.config.width, s.config.height) = (to.width, to.height);
            s.configured = false;
            other = true;
        }
        if self.size.replace(size) != size {
            self.handler.event(WindowEvent::Resized(size));
        }
        self.apply_region();
        if self.shown.get() {
            self.wanted.set(true);
            if other {
                // Now rather than at the next refresh, which would show the old frame stretched.
                self.draw(true);
            }
            self.pace();
        }
    }

    fn check_state(&self) {
        let now = self.with(native_window::state_of);
        if let Some(now) = now
            && self.state.replace(now) != now
        {
            self.handler.event(WindowEvent::StateChanged(now));
            self.pace();
        }
    }

    fn check_screen(&self) {
        let monitor = self.with(|w| w.current_monitor()).flatten();
        self.refresh.set(refresh_of(monitor.as_ref()));
        let now = monitor.as_ref().map(screen_id);
        if self.screen.replace(now) != now {
            self.handler.event(WindowEvent::ScreenChanged(now));
        }
    }

    /// Who gets the keys that arrive here: the popup that holds the keyboard, if there is one.
    fn keys_to(&self) -> Rc<dyn WindowHandler> {
        let top = self.platform.upgrade().and_then(|p| p.grabber());
        top.map_or_else(|| self.handler.clone(), |t| t.handler.clone())
    }

    pub fn event(&self, e: RuneEvent) {
        let (pos, modifiers, time_ms) = (self.pointer.get(), keys::modifiers(self.held.get()), now_ms());
        match e {
            RuneEvent::RedrawRequested => {
                // The app's, or the system's after it lost the contents.
                let again = !self.wanted.get();
                self.draw(again);
                self.pace();
            }
            RuneEvent::Resized(to) => self.resized(to),
            RuneEvent::ScaleFactorChanged { scale_factor, .. } => {
                let scale = scale_factor * zoom();
                if self.scale.replace(scale) != scale {
                    self.handler.event(WindowEvent::ScaleChanged(scale));
                    self.request_frame();
                }
            }
            RuneEvent::Moved(_) => {
                if !self.is_minimized() {
                    if let Some(p) = self.position() {
                        self.handler.event(WindowEvent::Moved(p));
                    }
                    self.check_screen();
                }
            }
            // They never have the keyboard for Windows.
            RuneEvent::Focused(_) if self.popup.is_some() => {}
            RuneEvent::Focused(on) => {
                if !on {
                    self.held.set(ModifiersState::empty());
                    if let Some(p) = self.platform.upgrade() {
                        p.dismiss(None);
                    }
                }
                self.handler.event(WindowEvent::ActiveChanged(on));
                self.check_state();
            }
            RuneEvent::CloseRequested => self.handler.event(WindowEvent::CloseRequested),
            RuneEvent::ModifiersChanged(m) => self.held.set(m.state()),
            RuneEvent::CursorMoved { position, .. } => {
                let pos = Point::new(position.x / self.scale.get(), position.y / self.scale.get());
                self.pointer.set(pos);
                self.handler.input(InputEvent::PointerMove { pos, modifiers, time_ms });
            }
            RuneEvent::CursorLeft { .. } => {
                self.handler.input(InputEvent::PointerLeave);
            }
            RuneEvent::MouseInput { state, button, .. } => {
                let platform = self.platform.upgrade();
                if platform.is_some_and(|p| {
                    if state.is_pressed() { p.swallows_press(self) } else { p.swallowed.replace(false) }
                }) {
                    return;
                }
                let button = keys::button(button);
                self.handler.input(if state.is_pressed() {
                    InputEvent::PointerPress { pos, button, modifiers, time_ms }
                } else {
                    InputEvent::PointerRelease { pos, button, modifiers, time_ms }
                });
            }
            RuneEvent::MouseWheel { delta, .. } => {
                let (angle, pixels) = wheel(delta, self.held.get().alt_key(), self.scale.get());
                let phase = ScrollPhase::None;
                let inverted = false;
                crate::scroll::deliver(phase, angle, pixels, |angle, pixels| {
                    self.handler.input(InputEvent::Wheel { pos, angle, pixels, inverted, phase, modifiers, time_ms })
                });
            }
            RuneEvent::Touch(touch) => self.touched(&touch, time_ms),
            RuneEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                let (key, text, modifiers) = keys::key(&event, self.held.get());
                self.keys_to().input(InputEvent::Key(KeyEvent {
                    pressed: event.state.is_pressed(),
                    key,
                    text,
                    modifiers,
                    repeat: event.repeat,
                    scan_code: 0,
                    plain: keys::plain(&event),
                    time_ms,
                }));
            }
            RuneEvent::Ime(Ime::Preedit(text, caret)) => {
                self.marked.set(!text.is_empty());
                let caret = caret.map(|c| c.1);
                self.keys_to().input(InputEvent::Ime(ImeEvent::Preedit { text, caret }));
            }
            RuneEvent::Ime(Ime::Commit(text)) => {
                self.marked.set(false);
                self.keys_to().input(InputEvent::Ime(ImeEvent::Commit(text)));
            }
            _ => {}
        }
    }

    fn touched(&self, touch: &Touch, time_ms: u64) {
        let pos = Point::new(touch.location.x / self.scale.get(), touch.location.y / self.scale.get());
        let phase = native_window::touch_phase(touch.phase);
        if phase == TouchPhase::Begin && self.platform.upgrade().is_some_and(|p| p.swallows_press(self)) {
            return;
        }
        let pressure = if matches!(phase, TouchPhase::Begin | TouchPhase::Update) { 1.0 } else { 0.0 };
        self.handler.input(InputEvent::Touch { id: touch.id, phase, pos, pressure, time_ms });
        self.handler.input(InputEvent::TouchFrame);
    }

    /// Tells Windows where the window takes input. Pixels of the frame count from its corner.
    fn apply_region(&self) {
        let region = self.region.borrow();
        let Some((h, k)) = self.hwnd().zip(Some(self.scale.get())) else { return };
        let Some((frame, content)) = ffi::frame(h).zip(self.content()) else { return };
        let (dx, dy) = (content.x - frame.x, content.y - frame.y);
        let parts = region.as_ref().map(|region| {
            let mut parts: Vec<Rect> =
                region.iter().map(|r| Rect::new(r.x * k + dx, r.y * k + dy, r.w * k, r.h * k)).collect();
            // The title bar and the borders stay.
            let (bottom, right) = (dy + content.h, dx + content.w);
            parts.push(Rect::new(0.0, 0.0, frame.w, dy));
            parts.push(Rect::new(0.0, bottom, frame.w, frame.h - bottom));
            parts.push(Rect::new(0.0, dy, dx, content.h));
            parts.push(Rect::new(right, dy, frame.w - right, content.h));
            parts.retain(|r| r.w > 0.0 && r.h > 0.0);
            parts
        });
        ffi::set_region(h, parts.as_deref());
    }

    pub fn later(&self, event: WindowEvent) {
        self.queue(|me| Later::Window(me, event));
    }

    fn queue(&self, what: impl FnOnce(Rc<Self>) -> Later) {
        if let Some(p) = self.platform.upgrade()
            && let Some(me) = p.window(self.id)
        {
            p.later(what(me));
        }
    }
}

impl Window for Win {
    fn id(&self) -> u64 {
        self.id
    }

    fn show(&self) {
        self.asked.set(true);
        self.queue(Later::Show);
    }

    fn hide(&self) {
        self.asked.set(false);
        if self.shown.replace(false) {
            self.withdraw();
            self.pace();
            self.later(WindowEvent::Hidden);
        }
    }

    fn close(&self) {
        self.asked.set(false);
        self.due.set(None);
        *self.target.borrow_mut() = None;
        // Ahead of hiding: it waits for its last picture to show, which a hidden window's may never do.
        *self.surface.borrow_mut() = None;
        if self.shown.replace(false) {
            self.withdraw();
        }
        if let Some(w) = self.window.borrow_mut().take() {
            w.set_visible(false);
            self.later(WindowEvent::Closed);
        }
    }

    fn request_frame(&self) {
        if !self.wanted.replace(true) {
            self.pace();
        }
    }

    fn scale(&self) -> f64 {
        self.scale.get()
    }

    fn size(&self) -> Size {
        self.size.get()
    }

    fn set_size(&self, size: Size) {
        if let Some(p) = &self.popup {
            p.wanted.set(size);
            self.place();
            return;
        }
        if let Some(e) = &self.edge {
            e.wanted.set(size);
            self.to_edge();
            return;
        }
        self.with(|w| w.request_inner_size(points(size)));
    }

    fn set_limits(&self, min: Size, max: Size) {
        let bounded = max.w.is_finite() || max.h.is_finite();
        self.with(|w| {
            w.set_min_inner_size((min.w > 0.0 || min.h > 0.0).then(|| points(min)));
            w.set_max_inner_size(bounded.then(|| points(finite(max))));
            w.set_resizable(!fixed(min, max));
        });
    }

    fn position(&self) -> Option<Point> {
        let content = self.content()?;
        Some(self.units()?.point(Point::new(content.x, content.y)))
    }

    fn set_position(&self, to: Point) {
        let monitors: Vec<_> = self.with(|w| w.available_monitors().collect()).unwrap_or_default();
        let on = monitors.iter().map(|m| (Units::of(m), geometry(m))).find(|(u, r)| u.rect(*r).contains(to));
        let Some(at) = on.map(|(u, _)| u).or_else(|| self.units()).map(|u| u.pixel(to)) else { return };
        let Some((f, content)) = self.hwnd().and_then(ffi::frame).zip(self.content()) else { return };
        let bar = content.y - f.y;
        let mut to = Point::new(f.x + at.x - content.x, f.y + at.y - content.y);
        if bar > 0.0 {
            let free: Vec<_> = monitors.iter().filter_map(|m| ffi::work_area(m.hmonitor())).collect();
            to = popup::reachable(Rect::new(to.x, to.y, f.w, f.h), bar, &free);
        }
        self.move_content(Point::new(to.x + content.x - f.x, to.y + bar));
    }

    fn set_title(&self, title: &str) {
        self.with(|w| w.set_title(title));
    }

    fn set_state(&self, state: WindowState) {
        self.with(|w| native_window::set_state(w, state));
    }

    fn set_cursor(&self, cursor: CursorShape) {
        self.with(|w| native_window::show_cursor(w, cursor));
    }

    fn activate(&self) {
        self.with(|w| {
            if w.is_minimized() == Some(true) {
                w.set_minimized(false);
            }
            w.focus_window();
        });
    }

    fn start_move(&self) {
        self.with(|w| w.drag_window().ok());
    }

    fn start_resize(&self, edges: u32) {
        let Some(to) = native_window::resize_direction(edges) else { return };
        self.with(|w| w.drag_resize_window(to).ok());
    }

    fn set_decorations(&self, on: bool) {
        self.with(|w| w.set_decorations(on));
        self.apply_region();
    }

    fn set_input_region(&self, region: Option<Vec<Rect>>) {
        if self.region.replace(region.clone()) != region {
            self.apply_region();
        }
    }

    /// A hint for compositors that ask for one.
    fn set_opaque_region(&self, _: Option<Vec<Rect>>) {}

    /// Without effect, as in dux-qt-runtime.
    fn set_blur_region(&self, _: Option<Vec<Rect>>) {}

    fn set_layer(&self, layer: &LayerSpec) {
        if let Some(e) = &self.edge {
            e.layer.replace(layer.clone());
            self.to_edge();
        }
    }

    fn reposition_popup(&self, anchor: PopupAnchor, size: Size) {
        if let Some(p) = &self.popup {
            p.anchor.set(anchor);
            p.wanted.set(size);
            self.place();
        }
    }

    fn set_ime(&self, state: Option<ImeState>) {
        *self.ime.borrow_mut() = state;
        match self.host() {
            Some(h) => h.apply_ime(),
            None => self.apply_ime(),
        }
    }

    // Nobody asks for it yet.
    fn set_accessibility(&self, _: Rc<AccessTree>) {}

    fn start_drag(&self, drag: DragSpec) {
        let started = self.platform.upgrade().is_some_and(|p| p.window(self.id).is_some_and(|me| p.drag(&me, drag)));
        if !started {
            self.later(WindowEvent::DragFinished(0));
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Hears of what Rune's events leave out.
struct Watch(Weak<RunePlatform>);

impl Win32ResizeModalHook for Watch {
    fn around_message(&self, _: HWND, msg: u32, _: usize, _: isize, next: &mut Win32Next<'_>) -> isize {
        use dux_scene::AppEvent::{HintsChanged, ScreensChanged};
        if let Some(p) = self.0.upgrade() {
            match msg {
                WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => p.held_up(true),
                WM_EXITSIZEMOVE | WM_EXITMENULOOP => p.held_up(false),
                WM_CLIPBOARDUPDATE => p.clipboard_changed(),
                WM_DISPLAYCHANGE => p.later(Later::App(ScreensChanged)),
                WM_SETTINGCHANGE => {
                    p.look_changed();
                    p.later(Later::App(HintsChanged));
                    // Where the taskbar is.
                    p.later(Later::App(ScreensChanged));
                }
                _ => {}
            }
        }
        next.call()
    }
}

fn make_surface(platform: &Rc<RunePlatform>, window: &Arc<RuneWindow>, transparent: bool) -> Result<Surface, String> {
    let size = window.inner_size();
    let raw = platform.draw.with(|painter| {
        painter.gpu.instance.create_surface(window.clone()).map_err(|e| format!("no surface: {e}"))
    })??;
    let config = gpu::SurfaceConfiguration {
        usage: gpu::TextureUsages::RENDER_ATTACHMENT,
        format: FORMAT,
        color_space: Default::default(),
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: gpu::PresentMode::Fifo,
        // Two images, as each frame waits for the one before.
        desired_maximum_frame_latency: 1,
        alpha_mode: if transparent { gpu::CompositeAlphaMode::PreMultiplied } else { gpu::CompositeAlphaMode::Opaque },
        view_formats: Vec::new(),
    };
    Ok(Surface { raw, config, configured: false, kept: Kept::default(), made: platform.draw.times_lost() })
}

/// Milliseconds since the first event.
fn now_ms() -> u64 {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    // 0 stands for no time.
    START.elapsed().as_millis() as u64 + 1
}

fn refresh_of(m: Option<&MonitorHandle>) -> Duration {
    let millihertz = m.and_then(|m| m.refresh_rate_millihertz()).filter(|r| *r >= 1000);
    millihertz.map_or(REFRESH, |r| Duration::from_secs_f64(1000.0 / f64::from(r)))
}

fn points(s: Size) -> LogicalSize<f64> {
    LogicalSize::new(s.w * zoom(), s.h * zoom())
}

/// Qt keeps windows at whole units.
fn to_logical(s: PhysicalSize<u32>, scale: f64) -> Size {
    Size::new((f64::from(s.width) / scale).round(), (f64::from(s.height) / scale).round())
}

/// More than any screen has, for no limit in one direction.
fn finite(s: Size) -> Size {
    Size::new(s.w.min(16384.0), s.h.min(16384.0))
}

/// Which takes the border and the maximize button away, as in Qt.
fn fixed(min: Size, max: Size) -> bool {
    min == max && min.w > 0.0 && min.h > 0.0
}

/// `angleDelta` and `pixelDelta`. Windows turns a wheel with Alt held sideways in Qt.
fn wheel(delta: MouseScrollDelta, sideways: bool, scale: f64) -> (Point, Option<Point>) {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => {
            let [x, y] = [x, y].map(|v| (f64::from(v) * 120.0).round());
            (if sideways && x == 0.0 { Point::new(y, 0.0) } else { Point::new(x, y) }, None)
        }
        MouseScrollDelta::PixelDelta(p) => {
            let p = Point::new(p.x / scale, p.y / scale);
            (Point::new((p.x * 2.0).round(), (p.y * 2.0).round()), Some(Point::new(p.x.round(), p.y.round())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_turn_as_in_qt() {
        let lines = |x, y, alt| wheel(MouseScrollDelta::LineDelta(x, y), alt, 1.0).0;
        assert_eq!(lines(0.0, -1.0, false), Point::new(0.0, -120.0));
        assert_eq!(lines(0.0, 0.25, false), Point::new(0.0, 30.0));
        assert_eq!(lines(0.0, 1.0, true), Point::new(120.0, 0.0));
        assert_eq!(lines(-1.0, 0.0, true), Point::new(-120.0, 0.0));
    }

    #[test]
    fn sizes_are_whole() {
        assert_eq!(to_logical(PhysicalSize::new(801, 600), 1.25), Size::new(641.0, 480.0));
        assert!(fixed(Size::new(10.0, 10.0), Size::new(10.0, 10.0)));
        assert!(!fixed(Size::default(), Size::default()));
    }
}
