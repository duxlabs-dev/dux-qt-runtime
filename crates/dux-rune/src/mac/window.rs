//! A window: its surface, when it draws, and its input.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_scene::{
    AccessTree, Button, CursorShape, DragSpec, Frame, ImeEvent, ImeState, InputEvent, KeyEvent, LayerSpec, Modifiers,
    Point, PopupAnchor, Rect, ScrollPhase, Size, Window, WindowEvent, WindowHandler, WindowRole, WindowSpec,
    WindowState,
};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSEvent, NSPopUpMenuWindowLevel, NSScreen, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowButton, NSWindowOcclusionState,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use rune_gpu as gpu;
use rune_window::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use rune_window::event::{Ime, MouseScrollDelta, TouchPhase as RunePhase, WindowEvent as RuneEvent};
use rune_window::event_loop::ActiveEventLoop;
use rune_window::keyboard::ModifiersState;
use rune_window::platform::macos::{MacosImeDocument, MonitorHandleExtMacOS, WindowAttributesExtMacOS, WindowExtMacOS};
use rune_window::window::{Window as RuneWindow, WindowAttributes, WindowId, WindowLevel};

use super::access::Access;
use super::ffi::DragSource;
use super::system::{self, Ticker};
use super::{Later, RunePlatform, clip, drag, ffi, image, keys};
use crate::gpu::FORMAT;
use crate::native_window::{self, FRAMELESS, NO_FOCUS, STAYS_ON_TOP, first_size};
use crate::popup;
use crate::render::{Kept, Region};
use crate::zoom::whole;

const NO_SHADOW: u32 = 0x4000_0000;
/// `Qt.ImhHiddenText`.
const HIDDEN_TEXT: u32 = 1;

/// How long a window shows the same picture before it gives back the image for the next one.
const STILL: Duration = Duration::from_secs(2);

struct Surface {
    // Ahead of the window it draws into, to go first.
    raw: gpu::Surface<'static>,
    config: gpu::SurfaceConfiguration,
    configured: bool,
    kept: Kept,
    /// The layer waits for the window's transaction.
    in_step: bool,
}

struct Popup {
    parent: Weak<MacWindow>,
    anchor: Cell<PopupAnchor>,
    /// Before the screen's edge took anything of it.
    wanted: Cell<Size>,
    grab: Cell<bool>,
}

pub(crate) struct MacWindow {
    id: u64,
    platform: Weak<RunePlatform>,
    pub handler: Rc<dyn WindowHandler>,
    surface: RefCell<Option<Surface>>,
    /// When it has been [`STILL`] since the last frame, until it has given back the image.
    rests: Cell<Option<Instant>>,
    /// Of the whole window with its title bar, at the last change of the size within.
    frame: Cell<Option<NSSize>>,
    /// Dropped after the surface, on close.
    window: RefCell<Option<Arc<RuneWindow>>>,
    rune_id: WindowId,
    ticker: RefCell<Option<Ticker>>,
    /// What the ticker calls. The first frame is on its way before there is one, which takes a while to make.
    tick: RefCell<Option<Rc<dyn Fn(f64, f64)>>>,
    /// When the frame being drawn is due, on [`system::uptime`]'s clock.
    due: Cell<f64>,
    grid: Cell<Option<crate::budget::Grid>>,
    /// The handler wants to be asked for a frame.
    wanted: Cell<bool>,
    /// The last frame, for redraws the system asks for.
    last: RefCell<Option<Frame>>,
    /// The external textures it shows. One of them changed if `repaint` is set.
    external: RefCell<BTreeSet<u64>>,
    repaint: Cell<bool>,
    /// The last frame isn't on the screen, as nobody could see the window.
    missed: Cell<bool>,
    /// Between the begin and the end of a scroll on a trackpad.
    scrolling: Cell<bool>,
    /// Whether the left button went down with Control, and so counts as the right one until it is up.
    as_right: Cell<bool>,
    /// The size of the last picture, in pixels.
    pictured: Cell<(u32, u32)>,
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
    pinch: Cell<(f64, f64)>,
    popup: Option<Popup>,
    cursor: Cell<CursorShape>,
    ime: RefCell<Option<ImeState>>,
    /// An input method is composing.
    marked: Cell<bool>,
    /// Where it takes input, if not everywhere.
    region: RefCell<Option<Vec<Rect>>>,
    /// Clicks go through to what is below for now.
    through: Cell<bool>,
    blur: RefCell<Option<Retained<NSVisualEffectView>>>,
    access: RefCell<Option<Rc<Access>>>,
    dragging: RefCell<Option<Retained<DragSource>>>,
    /// The `Qt.DropAction` with which the handler takes the drag that is over the window, 0 for none.
    pub drop_action: Cell<u32>,
    pub drop_at: Cell<(Point, u32)>,
}

impl std::fmt::Debug for MacWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacWindow").field("id", &self.id).field("size", &self.size.get()).finish_non_exhaustive()
    }
}

impl MacWindow {
    pub fn open(
        platform: Weak<RunePlatform>,
        l: &ActiveEventLoop,
        id: u64,
        spec: &WindowSpec,
        handler: Rc<dyn WindowHandler>,
    ) -> Result<Rc<Self>, String> {
        possible(spec)?;
        let popup = match &spec.role {
            WindowRole::Toplevel { .. } => None,
            WindowRole::Popup { parent, anchor, grab, .. } => {
                let platform = platform.upgrade().ok_or("the platform is gone")?;
                let parent = platform.window(parent.id()).ok_or("the popup's parent is closed")?;
                Some(Popup {
                    parent: Rc::downgrade(&parent),
                    anchor: Cell::new(*anchor),
                    wanted: Cell::new(spec.size),
                    grab: Cell::new(*grab),
                })
            }
            WindowRole::Layer(_) | WindowRole::Lock { .. } => None,
        };
        let size = first_size(spec);
        let mut a = WindowAttributes::default()
            .with_title(spec.title.clone())
            .with_inner_size(points(size))
            .with_transparent(spec.transparent)
            .with_decorations(spec.decorations && spec.flags & FRAMELESS == 0 && popup.is_none())
            .with_has_shadow(spec.flags & NO_SHADOW == 0)
            .with_active(spec.flags & NO_FOCUS == 0 && popup.is_none())
            .with_visible(false);
        if spec.min.w > 0.0 || spec.min.h > 0.0 {
            a = a.with_min_inner_size(points(spec.min));
        }
        if spec.max.w.is_finite() || spec.max.h.is_finite() {
            a = a.with_max_inner_size(points(finite(spec.max)));
        }
        if spec.flags & STAYS_ON_TOP != 0 {
            a = a.with_window_level(WindowLevel::AlwaysOnTop);
        }
        let window = Arc::new(l.create_window(a).map_err(|e| format!("no window: {e}"))?);
        let surface = make_surface(&platform, &window, spec.transparent)?;
        let scale = window.scale_factor() * system::zoom();
        let me = Rc::new(Self {
            id,
            platform,
            handler,
            surface: RefCell::new(Some(surface)),
            rests: Cell::new(None),
            frame: Cell::new(None),
            rune_id: window.id(),
            ticker: RefCell::default(),
            tick: RefCell::default(),
            grid: Cell::default(),
            due: Cell::new(0.0),
            wanted: Cell::new(true),
            last: RefCell::default(),
            external: RefCell::default(),
            repaint: Cell::new(false),
            missed: Cell::new(false),
            scrolling: Cell::new(false),
            as_right: Cell::new(false),
            pictured: Cell::default(),
            transparent: spec.transparent,
            asked: Cell::new(false),
            shown: Cell::new(false),
            scale: Cell::new(scale),
            size: Cell::new(to_logical(window.inner_size(), scale)),
            state: Cell::default(),
            screen: Cell::new(screen_of(&window)),
            pointer: Cell::default(),
            held: Cell::new(ModifiersState::empty()),
            pinch: Cell::new((1.0, 0.0)),
            popup,
            cursor: Cell::default(),
            ime: RefCell::default(),
            marked: Cell::new(false),
            region: RefCell::default(),
            through: Cell::new(false),
            blur: RefCell::default(),
            access: RefCell::default(),
            dragging: RefCell::default(),
            drop_action: Cell::default(),
            drop_at: Cell::default(),
            window: RefCell::new(Some(window)),
        });
        let weak = Rc::downgrade(&me);
        let tick = Rc::new(move |due: f64, seen: f64| {
            if let Some(w) = weak.upgrade() {
                w.due.set(due);
                // The display link accounts for variable refresh and moving
                // a surface between monitors.
                let period = due - seen;
                if (0.001..=0.1).contains(&period) {
                    let elapsed = (system::uptime() - seen).clamp(0., 0.1);
                    w.grid.set(Some(crate::budget::Grid {
                        seen: Instant::now() - Duration::from_secs_f64(elapsed),
                        refresh: Duration::from_secs_f64(period),
                    }));
                }
                w.with(|w| w.request_redraw());
            }
        });
        *me.tick.borrow_mut() = Some(tick);
        if let Some(w) = me.ns() {
            if me.popup.is_some() {
                w.setLevel(NSPopUpMenuWindowLevel);
            }
            if me.popup.is_some() || spec.flags & NO_FOCUS != 0 {
                ffi::never_take_keys(&w);
            }
        }
        if let Some(view) = me.view() {
            let access = Access::new(&view, Rc::downgrade(&me));
            me.with(|w| w.set_a11y_view_handler(Some(access.clone())));
            *me.access.borrow_mut() = Some(access);
        }
        me.back();
        me.center(spec, l);
        me.take_drops();
        if spec.state != WindowState::Normal {
            me.set_state(spec.state);
        }
        Ok(me)
    }

    pub fn rune_id(&self) -> WindowId {
        self.rune_id
    }

    fn with<R>(&self, f: impl FnOnce(&RuneWindow) -> R) -> Option<R> {
        let w = self.window.borrow().clone();
        w.map(|w| f(&w))
    }

    pub fn view(&self) -> Option<Retained<NSView>> {
        self.with(ffi::view).flatten()
    }

    fn missing(&self, what: &str) {
        if let Some(p) = self.platform.upgrade() {
            p.missing(what);
        }
    }

    pub fn ns(&self) -> Option<Retained<NSWindow>> {
        self.view()?.window()
    }

    /// The window that has the keyboard while a chain of popups that ends here holds it.
    fn host(&self) -> Option<Rc<Self>> {
        let mut at = self.popup.as_ref()?.parent.upgrade()?;
        while let Some(p) = &at.popup {
            at = p.parent.upgrade()?;
        }
        Some(at)
    }

    /// Puts a new window's content in the middle of its parent's or of the screen's free area, on the pixels Qt picks.
    fn center(&self, spec: &WindowSpec, l: &ActiveEventLoop) -> Option<()> {
        let parent = match &spec.role {
            WindowRole::Toplevel { parent } => parent.as_ref(),
            _ => return None,
        };
        let parent = parent.and_then(|w| self.platform.upgrade()?.window(w.id()));
        let within = match parent {
            Some(p) => {
                let (at, size) = (p.position()?, p.size.get());
                system::times(Rect::new(at.x, at.y, size.w, size.h), system::zoom())
            }
            None => {
                let main = || l.primary_monitor().map(|m| m.native_id());
                let screen = spec.screen.and_then(|id| u32::try_from(id).ok());
                screen.and_then(system::free_area).or_else(|| system::free_area(main()?))?
            }
        };
        let (w, size) = (self.ns()?, points(self.size.get()));
        let middle = |at: f64, room: f64, size: f64| at + ((room - 1.0) / 2.0).floor() - ((size - 1.0) / 2.0).floor();
        let (x, y) = (middle(within.x, within.w, size.width), middle(within.y, within.h, size.height));
        let content = w.contentRectForFrameRect(w.frame());
        let below = content.origin.y - w.frame().origin.y;
        let bottom = system::main_height(MainThreadMarker::new()?) - y - size.height;
        w.setFrameOrigin(NSPoint::new(x, bottom - below));
        Some(())
    }

    /// What shows through a transparent window: the desktop, but under a title bar the window's own colour, as with Qt.
    /// The title bar is see-through itself without it.
    fn back(&self) {
        if self.transparent
            && let Some(w) = self.ns()
        {
            let framed = self.with(|w| w.is_decorated()) == Some(true);
            let color = if framed { NSColor::windowBackgroundColor() } else { NSColor::clearColor() };
            w.setBackgroundColor(Some(&color));
        }
    }

    pub fn popup_parent(&self) -> Option<Rc<Self>> {
        self.popup.as_ref()?.parent.upgrade()
    }

    /// Puts a popup next to its parent's anchor.
    fn place(&self) -> Option<()> {
        let popup = self.popup.as_ref()?;
        let (parent, w) = (popup.parent.upgrade()?, self.ns()?);
        let mtm = MainThreadMarker::new()?;
        let screen = system::free_area(u32::try_from(parent.screen.get()?).ok()?)?;
        let k = system::zoom();
        let screen = system::times(screen, 1.0 / k);
        let r = popup::place(&popup.anchor.get(), parent.position()?, popup.wanted.get(), screen);
        let r = system::times(Rect::new(whole(r.x, k), whole(r.y, k), r.w, r.h), k);
        // Whole points keep the pixels where they were drawn.
        let (w_, h) = (r.w.round().max(1.0), r.h.round().max(1.0));
        let y = system::main_height(mtm) - r.y.round() - h;
        w.setFrame_display(NSRect::new(NSPoint::new(r.x.round(), y), NSSize::new(w_, h)), false);
        Some(())
    }

    fn take_drops(self: &Rc<Self>) {
        let to = drag::Destination { window: Rc::downgrade(self) };
        self.with(|w| w.set_drag_destination(&clip::taken(), Some(Rc::new(to))));
    }

    pub fn access_tree(&self) -> Option<Rc<AccessTree>> {
        self.access.borrow().as_ref().map(|a| a.tree())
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
                w.discard_marked_text();
                w.set_ime_allowed(false);
            }
            w.set_ime_allowed(state.is_some());
            if let Some(s) = &state {
                let k = system::zoom();
                let at = LogicalPosition::new((s.caret.x + offset.x) * k, (s.caret.y + offset.y) * k);
                w.set_ime_cursor_area(at, points(Size::new(s.caret.w.max(1.0), s.caret.h)));
            }
            // What is typed into a password is nobody's business.
            w.set_ime_document(state.filter(|s| s.hints & HIDDEN_TEXT == 0).map(|s| MacosImeDocument {
                selection: s.cursor.min(s.anchor)..s.cursor.max(s.anchor),
                text: s.text,
                start_offset: 0,
            }));
        });
    }

    /// Text from an input method, or the menu of accents, which can take the place of text that is there.
    fn composed(&self, event: ImeEvent) {
        let to = self.keys_to();
        let over = self.with(|w| w.take_ime_replacement()).flatten();
        let marks = matches!(&event, ImeEvent::Preedit { text, .. } if !text.is_empty());
        self.marked.set(false);
        match (over, event) {
            (Some(range), ImeEvent::Commit(text)) => {
                to.input(InputEvent::Ime(ImeEvent::Replace { range, text }));
            }
            (over, event) => {
                if let Some(range) = over {
                    to.input(InputEvent::Ime(ImeEvent::Replace { range, text: String::new() }));
                }
                to.input(InputEvent::Ime(event));
            }
        }
        self.marked.set(marks);
    }

    /// Whether part of the window lets clicks through, so that the pointer has to be watched.
    pub fn has_holes(&self) -> bool {
        self.shown.get() && self.region.borrow().is_some()
    }

    /// AppKit has no input regions. The window takes the mouse only while the pointer is over its region.
    pub fn check_region(&self) {
        // A drag that started inside goes on outside.
        if NSEvent::pressedMouseButtons() != 0 && !self.through.get() {
            return;
        }
        let Some((view, w)) = self.view().and_then(|v| Some((v.clone(), v.window()?))) else { return };
        let through = self.region.borrow().as_ref().is_some_and(|r| {
            let p = view.convertPoint_fromView(w.convertPointFromScreen(NSEvent::mouseLocation()), None);
            !r.iter().any(|r| r.contains(Point::new(p.x / system::zoom(), p.y / system::zoom())))
        });
        if self.through.replace(through) != through {
            w.setIgnoresMouseEvents(through);
            if through {
                self.input_later(InputEvent::PointerLeave);
            }
        }
    }

    /// The first frame is drawn ahead of the window's appearance, so that it doesn't flash empty.
    pub fn show_now(&self) {
        if !self.asked.get() || self.window.borrow().is_none() || self.shown.replace(true) {
            return;
        }
        self.place();
        self.frame.set(self.ns().map(|w| w.frame().size));
        self.wanted.set(true);
        self.draw(true);
        if !self.shown.get() {
            return;
        }
        let parent = self.popup_parent().and_then(|p| p.ns());
        if let (Some(parent), Some(w)) = (&parent, self.ns()) {
            ffi::add_child(parent, &w);
            // Which is at its parent's level once added.
            w.setLevel(NSPopUpMenuWindowLevel);
            w.orderFront(None);
        } else {
            self.with(|w| w.set_visible(true));
        }
        self.handler.event(WindowEvent::Shown);
        if !self.shown.get() {
            return;
        }
        self.pace();
        if let Some(p) = self.platform.upgrade() {
            p.watch_pointer();
            if self.popup.as_ref().is_some_and(|p| p.grab.get())
                && let Some(me) = p.window(self.id)
            {
                p.grab(&me);
                self.handler.event(WindowEvent::ActiveChanged(true));
            }
        }
        self.check_region();
    }

    fn covered(&self) -> bool {
        self.ns().is_some_and(|w| !w.occlusionState().contains(NSWindowOcclusionState::Visible))
    }

    /// The size in pixels of what the window shows, and whether it is covered.
    pub fn picture(&self) -> ((u32, u32), bool) {
        (self.pictured.get(), self.covered())
    }

    /// Lets go of what a shown window holds.
    fn withdraw(&self) {
        if let (Some(parent), Some(w)) = (self.popup_parent().and_then(|p| p.ns()), self.ns()) {
            parent.removeChildWindow(&w);
        }
        self.with(|w| w.set_visible(false));
        if let Some(p) = self.platform.upgrade() {
            p.watch_pointer();
            if p.ungrab(self) {
                self.later(WindowEvent::ActiveChanged(false));
                if let Some(h) = self.host() {
                    h.apply_ime();
                }
            }
        }
    }

    pub fn refresh_grid(&self) -> Option<crate::budget::Grid> {
        if self.shown.get() { self.grid.get() } else { None }
    }

    /// Runs the ticker while a frame is wanted.
    fn pace(&self) {
        let run = (self.wanted.get() || self.repaint.get()) && self.shown.get();
        if run && let Some(tick) = self.tick.take() {
            *self.ticker.borrow_mut() = self.view().and_then(|v| Ticker::new(&v, tick));
        }
        match &*self.ticker.borrow() {
            Some(t) => t.set_paused(!run),
            None if run => {
                self.with(|w| w.request_redraw());
            }
            None => {}
        }
    }

    /// Draws the handler's next frame, or with `again` the last one if there is no new one.
    ///
    /// Also for a covered window that has no picture of its size: that is what shows first when it is uncovered. A
    /// window about to appear is such a one, as AppKit calls it covered.
    fn draw(&self, again: bool) {
        let again = self.repaint.replace(false) || again;
        let mut fresh = None;
        if self.wanted.replace(false) {
            let ahead = Duration::from_secs_f64((self.due.get() - system::uptime()).clamp(0.0, 0.1));
            fresh = self.handler.frame(Instant::now() + ahead);
        }
        if fresh.is_none() && !again {
            return;
        }
        if fresh.is_some() {
            *self.last.borrow_mut() = fresh;
        }
        let last = self.last.borrow();
        let (Some(frame), Some(platform)) = (&*last, self.platform.upgrade()) else { return };
        let mut surface = self.surface.borrow_mut();
        let Some(s) = &mut *surface else { return };
        let resizing = self.view().is_some_and(|v| v.inLiveResize());
        if s.in_step != resizing {
            s.in_step = resizing;
            gpu::with_layer(&s.raw, |layer| ffi::metal_layer(layer).setPresentsWithTransaction(resizing));
        }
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
                let unseen = self.pictured.get() != (s.config.width, s.config.height) && self.covered();
                let next = |raw: &gpu::Surface<'static>| {
                    if unseen {
                        gpu::metal::get_current_texture_ignoring_occlusion(raw)
                    } else {
                        raw.get_current_texture()
                    }
                };
                use gpu::CurrentSurfaceTexture as T;
                match next(&s.raw) {
                    T::Success(t) => Ok(t),
                    // Drawable, but no longer the window's size: fine for this frame.
                    T::Suboptimal(t) => {
                        s.configured = false;
                        Ok(t)
                    }
                    T::Outdated | T::Lost => {
                        s.raw.configure(device, &s.config);
                        match next(&s.raw) {
                            T::Success(t) | T::Suboptimal(t) => Ok(t),
                            _ => Err(true),
                        }
                    }
                    T::Timeout => Err(true),
                    // Nobody can see it. The window asks again once it is uncovered.
                    _ => Err(false),
                }
            };
            let target = target().inspect_err(|_| drop(painter.draw(None, |_| {})))?;
            let view = target.texture.create_view(&Default::default());
            // A layer's images don't keep what was drawn into them.
            let problems = painter.draw(Some((&view, &Region::whole(size))), |_| {});
            s.kept.show();
            self.with(|w| w.pre_present_notify());
            target.present();
            self.pictured.set(size);
            self.rests.set(Some(Instant::now() + STILL));
            if painter.restless() {
                self.repaint.set(true);
            }
            Ok(problems)
        });
        match drawn {
            Ok(Ok(problems)) => problems.iter().for_each(|p| platform.complain(p)),
            Ok(Err(true)) => self.repaint.set(true),
            Ok(Err(false)) => self.missed.set(true),
            Err(e) => platform.complain(&e),
        }
    }

    /// Gives back the image that isn't on the screen once the window is still, and says when to ask again otherwise.
    pub fn rest(&self) -> Option<Instant> {
        let at = self.rests.get()?;
        if Instant::now() < at {
            return Some(at);
        }
        self.rests.set(None);
        if let Some(s) = &*self.surface.borrow()
            && s.configured
        {
            // A layer only lets go of its images for another size. The picture stays until the next one.
            let (w, h) = (f64::from(s.config.width), f64::from(s.config.height));
            gpu::with_layer(&s.raw, |layer| {
                let layer = ffi::metal_layer(layer);
                layer.setDrawableSize(NSSize::new(w, h + 1.0));
                layer.setDrawableSize(NSSize::new(w, h));
            });
        }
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
        // On its way into full screen and back, only the title bar goes or comes first. A picture of that takes the
        // layer's last image: the one of the real size, right behind, waits a second for another and never shows.
        let frame = self.ns().map(|w| w.frame().size);
        let passing = self.frame.replace(frame) == frame && frame.is_some();
        let size = to_logical(to, self.scale.get());
        if let Some(s) = &mut *self.surface.borrow_mut() {
            let (w, h) = (to.width.max(1), to.height.max(1));
            if (s.config.width, s.config.height) != (w, h) {
                (s.config.width, s.config.height) = (w, h);
                s.configured = false;
            }
        }
        if self.size.replace(size) != size {
            self.handler.event(WindowEvent::Resized(size));
        }
        self.check_state();
        if self.shown.get() {
            // Now rather than at the next refresh, which would show the old frame stretched.
            self.wanted.set(true);
            if passing {
                self.repaint.set(true);
            } else {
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
        }
    }

    fn check_screen(&self) {
        let now = self.with(screen_of).flatten();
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
        let now = system::current_event();
        let (pos, modifiers, time_ms) = (self.pointer.get(), keys::modifiers(self.held.get()), now.time_ms);
        match e {
            RuneEvent::RedrawRequested => {
                // The ticker's, or the system's after it lost the contents.
                let again = !self.wanted.get();
                self.draw(again);
                self.pace();
            }
            RuneEvent::Resized(to) => self.resized(to),
            RuneEvent::ScaleFactorChanged { scale_factor, .. } => {
                let scale = scale_factor * system::zoom();
                if self.scale.replace(scale) != scale {
                    if let Some(a) = &*self.access.borrow() {
                        a.update();
                    }
                    self.handler.event(WindowEvent::ScaleChanged(scale));
                    self.request_frame();
                }
            }
            RuneEvent::Moved(_) => {
                if let Some(p) = self.position() {
                    self.handler.event(WindowEvent::Moved(p));
                }
                self.check_screen();
            }
            RuneEvent::ScreenChanged => self.check_screen(),
            RuneEvent::Occluded(hidden) => {
                self.check_state();
                if !hidden {
                    if self.missed.take() {
                        self.repaint.set(true);
                    }
                    self.request_frame();
                    self.pace();
                }
            }
            // They never have the keyboard for AppKit.
            RuneEvent::Focused(_) if self.popup.is_some() => {}
            RuneEvent::Focused(on) => {
                if !on {
                    self.held.set(ModifiersState::empty());
                    if let Some(p) = self.platform.upgrade() {
                        p.dismiss(None);
                    }
                }
                if let Some(a) = &*self.access.borrow() {
                    a.set_focused(on);
                }
                self.handler.event(WindowEvent::ActiveChanged(on));
                self.check_state();
            }
            RuneEvent::CloseRequested => self.handler.event(WindowEvent::CloseRequested),
            RuneEvent::ModifiersChanged(m) => self.held.set(m.state()),
            RuneEvent::CursorMoved { position, .. } => {
                let pos = Point::new(position.x / self.scale.get(), position.y / self.scale.get());
                self.pointer.set(pos);
                // rune-window says so before each turn of the wheel. In Qt only a mouse that moves hovers.
                if now.scrolls {
                    return;
                }
                if self.popup.is_some() {
                    // AppKit only minds the cursors of the window that has the keyboard.
                    keys::set_cursor(self.cursor.get());
                }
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
                let button = seen_button(keys::button(button), state.is_pressed(), modifiers, &self.as_right);
                self.handler.input(if state.is_pressed() {
                    InputEvent::PointerPress { pos, button, modifiers, time_ms }
                } else {
                    InputEvent::PointerRelease { pos, button, modifiers, time_ms }
                });
            }
            RuneEvent::MouseWheel { delta, inverted, momentum_follows, .. } => {
                // Qt leaves scrolling as the system gives it.
                let (angle, pixels) = wheel(delta, self.scale.get() / system::zoom());
                let phase = scroll_phase(now.phase, now.momentum, &self.scrolling, momentum_follows == Some(true));
                let still = angle == Point::default() && pixels.is_none_or(|p| p == Point::default());
                if still && phase != ScrollPhase::Begin && phase != ScrollPhase::End {
                    return;
                }
                let inverted = inverted == Some(true);
                crate::scroll::deliver(phase, angle, pixels, |angle, pixels| {
                    self.handler.input(InputEvent::Wheel { pos, angle, pixels, inverted, phase, modifiers, time_ms })
                });
            }
            RuneEvent::PinchGesture { delta, phase, .. } => self.pinched(phase, delta, 0.0, time_ms),
            RuneEvent::RotationGesture { delta, phase, .. } => self.pinched(phase, 0.0, f64::from(delta), time_ms),
            RuneEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                // A key that an input method turned into another text, such as a comma into a Chinese one.
                if let Some(text) = self.with(|w| w.take_direct_commit()).flatten() {
                    return self.composed(ImeEvent::Commit(text));
                }
                let (key, text, modifiers) = keys::key(&event, self.held.get());
                self.key(KeyEvent {
                    pressed: event.state.is_pressed(),
                    key,
                    text,
                    modifiers,
                    repeat: event.repeat,
                    scan_code: 0,
                    plain: keys::plain(&event),
                    time_ms,
                });
            }
            RuneEvent::Ime(Ime::Preedit(text, caret)) => {
                let caret = caret.map(|c| c.1);
                self.composed(ImeEvent::Preedit { text, caret });
            }
            RuneEvent::Ime(Ime::Commit(text)) => {
                self.composed(ImeEvent::Commit(text));
            }
            _ => {}
        }
    }

    /// What the app has no use for does what it does in any window of a Mac.
    pub fn key(&self, e: KeyEvent) {
        let (key, held, first) = (char::from_u32(e.key), e.modifiers, e.pressed && !e.repeat);
        if self.keys_to().input(InputEvent::Key(e)) || !first {
            return;
        }
        let Some(w) = self.ns() else { return };
        let has = |button| w.standardWindowButton(button).is_some_and(|b| b.isEnabled());
        match key {
            Some('W') if held == Modifiers::CONTROL && has(NSWindowButton::CloseButton) => w.performClose(None),
            Some('M') if held == Modifiers::CONTROL && has(NSWindowButton::MiniaturizeButton) => {
                w.performMiniaturize(None);
            }
            Some('F') if held == Modifiers::CONTROL.with(Modifiers::META) && has(NSWindowButton::ZoomButton) => {
                w.toggleFullScreen(None);
            }
            _ => {}
        }
    }

    pub fn press_later(&self, key: u32, modifiers: Modifiers) {
        let time_ms = system::current_event().time_ms;
        for pressed in [true, false] {
            let text = String::new();
            let e = KeyEvent { pressed, key, text, modifiers, repeat: false, scan_code: 0, plain: key, time_ms };
            self.input_later(InputEvent::Key(e));
        }
    }

    /// AppKit gives steps, where QML's handlers take the whole since the start.
    fn pinched(&self, phase: RunePhase, scale: f64, degrees: f64, time_ms: u64) {
        let (s, r) = if phase == RunePhase::Started { (1.0, 0.0) } else { self.pinch.get() };
        // AppKit turns counter-clockwise, QML clockwise.
        let (scale, rotation) = (s * (1.0 + scale), r - degrees);
        self.pinch.set((scale, rotation));
        let phase = native_window::touch_phase(phase);
        self.handler.input(InputEvent::Pinch { phase, pos: self.pointer.get(), scale, rotation, time_ms });
    }

    pub fn later(&self, event: WindowEvent) {
        self.queue(|me| Later::Window(me, event));
    }

    pub fn input_later(&self, event: InputEvent) {
        self.queue(|me| Later::Input(me, event));
    }

    fn queue(&self, what: impl FnOnce(Rc<Self>) -> Later) {
        if let Some(p) = self.platform.upgrade()
            && let Some(me) = p.window(self.id)
        {
            p.later(what(me));
        }
    }
}

impl Window for MacWindow {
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
            // What it shows may be out of date when it comes back.
            self.pictured.take();
            self.later(WindowEvent::Hidden);
        }
    }

    fn close(&self) {
        self.asked.set(false);
        if self.shown.replace(false) {
            self.withdraw();
        }
        if let Some(w) = self.ns() {
            ffi::may_take_keys(&w);
        }
        *self.access.borrow_mut() = None;
        self.tick.take();
        *self.ticker.borrow_mut() = None;
        *self.surface.borrow_mut() = None;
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
        self.with(|w| w.request_inner_size(points(size)));
    }

    fn set_limits(&self, min: Size, max: Size) {
        let bounded = max.w.is_finite() || max.h.is_finite();
        let max = finite(max);
        self.with(|w| {
            w.set_min_inner_size((min.w > 0.0 || min.h > 0.0).then(|| points(min)));
            w.set_max_inner_size(bounded.then(|| points(max)));
        });
    }

    fn position(&self) -> Option<Point> {
        let (scale, k) = (self.scale.get(), system::zoom());
        let p = self.with(|w| w.inner_position().ok()).flatten()?;
        Some(Point::new(whole(f64::from(p.x) / scale, k), whole(f64::from(p.y) / scale, k)))
    }

    fn set_position(&self, to: Point) {
        let (Some(w), Some(mtm)) = (self.ns(), MainThreadMarker::new()) else { return };
        let k = system::zoom();
        let (content, frame) = (w.contentRectForFrameRect(w.frame()), w.frame());
        let bar = frame.size.height - content.size.height;
        let frame = Rect::new(to.x * k, to.y * k - bar, frame.size.width, frame.size.height);
        let screens: Vec<_> = NSScreen::screens(mtm)
            .iter()
            .map(|s| system::from_ns(system::main_height(mtm), s.visibleFrame()))
            .collect();
        let at = if bar > 0.0 { popup::reachable(frame, bar, &screens) } else { Point::new(frame.x, frame.y) };
        w.setFrameOrigin(NSPoint::new(at.x, system::main_height(mtm) - at.y - frame.h));
    }

    fn set_title(&self, title: &str) {
        self.with(|w| w.set_title(title));
    }

    fn set_state(&self, state: WindowState) {
        self.with(|w| native_window::set_state(w, state));
        if state == WindowState::Fullscreen && self.state.get() == state {
            // Asked to be something else besides, which it can't. No change will say so.
            self.later(WindowEvent::StateChanged(state));
        }
    }

    fn set_cursor(&self, cursor: CursorShape) {
        self.cursor.set(cursor);
        self.with(|w| native_window::show_cursor(w, cursor));
    }

    fn activate(&self) {
        self.with(|w| w.focus_window());
    }

    fn start_move(&self) {
        self.with(|w| w.drag_window().ok());
    }

    fn start_resize(&self, edges: u32) {
        let Some(to) = native_window::resize_direction(edges) else { return };
        if self.with(|w| w.drag_resize_window(to).is_err()) == Some(true) {
            self.missing("resizing by a program's own handles");
        }
    }

    fn set_decorations(&self, on: bool) {
        self.with(|w| w.set_decorations(on));
        self.back();
    }

    fn set_input_region(&self, region: Option<Vec<Rect>>) {
        *self.region.borrow_mut() = region;
        if let Some(p) = self.platform.upgrade() {
            p.watch_pointer();
        }
        self.check_region();
    }

    /// A hint for compositors that ask for one. AppKit doesn't.
    fn set_opaque_region(&self, _: Option<Vec<Rect>>) {}

    /// The window has to be transparent for it to show.
    fn set_blur_region(&self, region: Option<Vec<Rect>>) {
        let region = region.filter(|r| r.iter().any(|r| !r.is_empty()));
        let mut blur = self.blur.borrow_mut();
        let Some(region) = region else {
            if let Some(b) = blur.take() {
                b.removeFromSuperview();
            }
            return;
        };
        let Some((view, mtm)) = self.view().zip(MainThreadMarker::new()) else { return };
        let b = blur.get_or_insert_with(|| {
            let b = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), view.frame());
            b.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
            b.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            b.setState(NSVisualEffectState::Active);
            b.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            ffi::add_behind(&view, &b);
            b
        });
        let size = self.size.get();
        let whole = region.iter().any(|r| r.x <= 0.0 && r.y <= 0.0 && r.right() >= size.w && r.bottom() >= size.h);
        let mask = || {
            let k = system::zoom();
            let region: Vec<_> = region.iter().map(|r| system::times(*r, k)).collect();
            image::mask(&region, Size::new(size.w * k, size.h * k))
        };
        b.setMaskImage((!whole).then(mask).flatten().as_deref());
    }

    fn set_layer(&self, _: &LayerSpec) {
        self.missing("a layer-shell window");
    }

    fn reposition_popup(&self, anchor: PopupAnchor, size: Size) {
        if let Some(p) = &self.popup {
            p.anchor.set(anchor);
            p.wanted.set(size);
            self.place();
        }
    }

    fn set_popup_grab(&self, grab: bool, _: Option<u64>) {
        if let Some(p) = &self.popup {
            p.grab.set(grab)
        }
    }

    fn set_ime(&self, state: Option<ImeState>) {
        *self.ime.borrow_mut() = state;
        match self.host() {
            Some(h) => h.apply_ime(),
            None => self.apply_ime(),
        }
    }

    fn set_accessibility(&self, tree: Rc<AccessTree>) {
        let access = self.access.borrow().clone();
        if let Some(a) = access {
            a.set(tree);
        }
    }

    fn start_drag(&self, spec: DragSpec) {
        let me = self.platform.upgrade().and_then(|p| p.window(self.id));
        let source = me.zip(self.view()).and_then(|(me, view)| drag::start(&me, &view, &spec));
        if source.is_none() {
            self.later(WindowEvent::DragFinished(0));
        }
        *self.dragging.borrow_mut() = source;
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Whether macOS has such windows.
pub(crate) fn possible(spec: &WindowSpec) -> Result<(), String> {
    match spec.role {
        WindowRole::Layer(_) | WindowRole::Lock { .. } => Err("macOS has no layer-shell or lock windows".into()),
        WindowRole::Toplevel { .. } | WindowRole::Popup { .. } => Ok(()),
    }
}

fn make_surface(platform: &Weak<RunePlatform>, window: &Arc<RuneWindow>, transparent: bool) -> Result<Surface, String> {
    let platform = platform.upgrade().ok_or("the platform is gone")?;
    let size = window.inner_size();
    platform.draw.with(|painter| {
        let raw = painter.gpu.instance.create_surface(window.clone()).map_err(|e| format!("no surface: {e}"))?;
        let caps = raw.get_capabilities(&painter.gpu.adapter);
        // Any mode but `Opaque` makes the layer translucent. Core Animation takes the pixels as premultiplied.
        let clear = caps.alpha_modes.iter().find(|m| **m != gpu::CompositeAlphaMode::Opaque);
        let config = gpu::SurfaceConfiguration {
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            format: FORMAT,
            color_space: Default::default(),
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: gpu::PresentMode::Fifo,
            // Two images. A third takes as much memory again, and the display link asks for one frame a refresh.
            desired_maximum_frame_latency: 1,
            alpha_mode: clear.filter(|_| transparent).copied().unwrap_or(gpu::CompositeAlphaMode::Opaque),
            view_formats: Vec::new(),
        };
        Ok(Surface { raw, config, configured: false, kept: Kept::default(), in_step: false })
    })?
}

fn points(s: Size) -> LogicalSize<f64> {
    let k = system::zoom();
    LogicalSize::new(whole(s.w * k, k), whole(s.h * k, k))
}

fn to_logical(s: PhysicalSize<u32>, scale: f64) -> Size {
    let k = system::zoom();
    Size::new(whole(f64::from(s.width) / scale, k), whole(f64::from(s.height) / scale, k))
}

/// AppKit's own stand-in for no limit.
fn finite(s: Size) -> Size {
    Size::new(s.w.min(1e6), s.h.min(1e6))
}

fn screen_of(w: &RuneWindow) -> Option<u64> {
    w.current_monitor().map(|m| u64::from(m.native_id()))
}

/// A press with Control asks for the context menu on macOS. Qt makes it one of the right button.
fn seen_button(button: Button, is_down: bool, held: Modifiers, as_right: &Cell<bool>) -> Button {
    if button != Button::LEFT {
        return button;
    }
    let is_right = if is_down { held.contains(Modifiers::META) } else { as_right.get() };
    as_right.set(is_down && is_right);
    if is_right { Button::RIGHT } else { button }
}

/// `angleDelta` and `pixelDelta` as Qt's Cocoa plugin works them out.
fn wheel(delta: MouseScrollDelta, scale: f64) -> (Point, Option<Point>) {
    match delta {
        MouseScrollDelta::PixelDelta(p) => {
            let p = Point::new(p.x / scale, p.y / scale);
            (Point::new((p.x * 2.0).round(), (p.y * 2.0).round()), Some(Point::new(p.x.round(), p.y.round())))
        }
        MouseScrollDelta::LineDelta(x, y) => {
            // AppKit speeds notches up. Qt gives one notch for any of them.
            let notch = |v: f32| (f64::from(v) * 10000.0).trunc().clamp(-120.0, 120.0);
            (Point::new(notch(x), notch(y)), None)
        }
    }
}

/// From `NSEventPhase` bits: began 1, stationary 2, changed 4, ended 8, cancelled 16, may begin 32.
/// As in Qt, fingers that rest first begin a scroll only once, and momentum goes on with the scroll of the fingers
/// if it `follows` at once. Otherwise it is a scroll of its own.
fn scroll_phase(phase: usize, momentum: usize, scrolling: &Cell<bool>, follows: bool) -> ScrollPhase {
    let begun = |on| if scrolling.replace(on) { ScrollPhase::Update } else { ScrollPhase::Begin };
    match (phase, momentum) {
        (0, 0) => ScrollPhase::None,
        (p, 0) if p & 33 != 0 => begun(true),
        (p, 0) if p & 8 != 0 && follows => ScrollPhase::Update,
        (p, 0) if p & 24 == 0 => ScrollPhase::Update,
        (_, m) if m & 1 != 0 => begun(true),
        (_, m) if m != 0 && m & 24 == 0 => ScrollPhase::Momentum,
        _ => {
            scrolling.set(false);
            ScrollPhase::End
        }
    }
}

#[cfg(test)]
mod tests {
    use rune_window::dpi::PhysicalPosition;

    use super::*;

    #[test]
    fn wheels_turn_as_in_qt() {
        let (angle, pixels) = wheel(MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -21.0)), 2.0);
        assert_eq!((angle.y, pixels.unwrap().y), (-21.0, -11.0));
        assert_eq!(wheel(MouseScrollDelta::LineDelta(0.0, 0.1), 2.0).0.y, 120.0);
        assert_eq!(wheel(MouseScrollDelta::LineDelta(0.0, -7.0), 1.0).0.y, -120.0);
    }

    #[test]
    fn control_makes_a_press_one_of_the_right_button() {
        let as_right = Cell::new(false);
        let seen = |button, is_down, held| seen_button(button, is_down, held, &as_right);
        // Control may be up before the button is.
        assert_eq!(seen(Button::LEFT, true, Modifiers::META), Button::RIGHT);
        assert_eq!(seen(Button::LEFT, false, Modifiers::NONE), Button::RIGHT);
        assert_eq!(seen(Button::LEFT, true, Modifiers::CONTROL), Button::LEFT);
        assert_eq!(seen(Button::LEFT, false, Modifiers::META), Button::LEFT);
        assert_eq!(seen(Button::MIDDLE, true, Modifiers::META), Button::MIDDLE);
    }

    #[test]
    fn scrolls_have_phases() {
        use ScrollPhase as P;
        let scrolling = Cell::new(false);
        let heard = |follows: bool, events: &[(usize, usize)]| {
            events.iter().map(|(p, m)| scroll_phase(*p, *m, &scrolling, follows)).collect::<Vec<_>>()
        };
        assert_eq!(heard(false, &[(0, 0), (1, 0), (4, 0), (8, 0)]), [P::None, P::Begin, P::Update, P::End]);
        // Fingers that rest on the trackpad first, and may lift again.
        assert_eq!(heard(false, &[(32, 0), (1, 0), (16, 0)]), [P::Begin, P::Update, P::End]);
        assert_eq!(heard(false, &[(32, 0), (16, 0), (1, 0), (8, 0)]), [P::Begin, P::End, P::Begin, P::End]);
        assert_eq!(heard(false, &[(0, 1), (0, 4), (0, 8)]), [P::Begin, P::Momentum, P::End]);
        assert_eq!(
            heard(true, &[(1, 0), (8, 0), (0, 1), (0, 4), (0, 8)])[1..],
            [P::Update, P::Update, P::Momentum, P::End]
        );
    }
}
