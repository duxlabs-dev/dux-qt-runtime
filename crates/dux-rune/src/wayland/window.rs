//! A window: its surface and role, what the compositor and the runtime agreed on, and when it draws.
//!
//! Each role lasts from `show` to `hide`. [`Wish`] carries the settings across roles.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::os::fd::AsFd;
use std::rc::{Rc, Weak};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dux_scene::{
    AccessTree, Color, CursorShape, DisplayList, DragSpec, Frame, ImeState, Insets, LayerSpec, Point, PopupAnchor,
    Rect, Size, Window, WindowEvent, WindowHandler, WindowRole, WindowSpec, WindowState,
};
use rune_gpu as gpu;
use rune_wayland::protocol::{
    wl_buffer::WlBuffer,
    wl_callback::{self, WlCallback},
    wl_seat::WlSeat,
    wl_shm::Format,
    wl_surface::{self, WlSurface},
};
use rune_wayland::wp::{
    fractional_scale::v1::client::wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    keyboard_shortcuts_inhibit::zv1::client::zwp_keyboard_shortcuts_inhibitor_v1::ZwpKeyboardShortcutsInhibitorV1,
    presentation_time::client::wp_presentation_feedback::{self, WpPresentationFeedback},
    viewporter::client::wp_viewport::WpViewport,
};
use rune_wayland::xdg::{
    decoration::zv1::client::zxdg_toplevel_decoration_v1::Mode,
    shell::client::xdg_toplevel::{ResizeEdge, XdgToplevel},
};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle};

use super::activation;
use super::blur::{self, Blur};
use super::client::Shows;
use super::desktop::Heard;
use super::frame::{self, Look, Part};
use super::leaving;
use super::link::{Link, State};
use super::lock::Lock;
use super::pace::{Grid, was_moving};
use super::role::{self, Place, Role};
use super::seat::Seat;
use super::units;
use super::{Later, RunePlatform};
use crate::atspi::Access;
use crate::gpu::{FORMAT, Gpu};
use crate::render::Kept;

mod canvas;
mod still;

pub(crate) use canvas::Canvas;
use canvas::Kit;
pub(super) use canvas::Modes;
use still::Still;

/// Of a window that asks for no size.
const UNSIZED: Size = Size { w: 160.0, h: 160.0 };
const FRAMELESS: u32 = 0x800;
/// How long a frame waits for the compositor to agree to its size.
const PATIENCE: Duration = Duration::from_millis(50);
/// Bridge brief holds in an animation, up to 100 ms at 60 Hz.
const LOCAL_TICKS: u8 = 6;
/// What moves where nobody sees it goes on at this pace after that. Short enough for `clock::STALLED`.
const UNSEEN_TICK: Duration = Duration::from_millis(33);
/// After this many of them a commit asks whether the window is seen at all. Of one that is covered, no answer comes.
const UNSEEN_TICKS: u8 = 150;

/// Which window an object was made for, and in which of its lives.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Of {
    pub window: u64,
    life: u64,
}

impl Of {
    pub fn surface(surface: &WlSurface) -> Option<Self> {
        Some(*surface.data::<Mutex<Self>>()?.lock().unwrap())
    }
}

struct Detached(Of);

struct Spare {
    surface: WlSurface,
    canvas: Canvas,
    of: Of,
    detached: bool,
    until: Instant,
}

impl Drop for Spare {
    fn drop(&mut self) {
        if !matches!(self.canvas, Canvas::None) {
            leaving::let_go(None, std::mem::take(&mut self.canvas), self.surface.clone());
        }
    }
}

struct Wish {
    title: String,
    app_id: String,
    min: Size,
    max: Size,
    state: WindowState,
    decorations: bool,
    own_frame: bool,
    screen: Option<u64>,
    input: Option<Vec<Rect>>,
    opaque: Option<Vec<Rect>>,
    blur: Option<Vec<Rect>>,
}

impl Wish {
    /// Where the compositor leaves it to the window.
    fn frames_itself(&self) -> bool {
        self.decorations && self.own_frame
    }
}

enum Kind {
    Toplevel { parent: Option<u64> },
    Popup { parent: Weak<WlWindow>, anchor: Cell<PopupAnchor>, grab: Cell<(bool, Option<u64>)> },
    Layer(RefCell<LayerSpec>),
    Lock { screen: u64 },
}

/// Asks whether the compositor took a popup's parent for one.
struct Settled(Of);

/// What a configure asks for, up to its serial.
#[derive(Clone, Copy, Default)]
pub(crate) struct Ask {
    /// Zero leaves a side to the window.
    pub size: Option<(i32, i32)>,
    pub state: WindowState,
    pub activated: bool,
    pub serial: Option<u32>,
}

/// A frame the GPU works on, that no commit has carried yet.
struct Drawn {
    /// `None` reuses the shown picture or delivers a pending transparent pixel.
    target: Option<crate::gpu::Drawn>,
    size: Size,
    scale: f64,
    /// What of other processes can be seen in it.
    shows: Shows,
}

/// What became of a frame.
enum Painted {
    Done(Vec<String>),
    /// It is painted once there is a canvas for it.
    Waits,
    Missed,
}

/// What covers a screen while the session is locked. It outlives its window: niri takes no second one for an output
/// from the same lock, and ends the connection.
pub(crate) struct Cover {
    pub screen: u64,
    live: Live,
    size: Size,
    given: (Size, Size),
    density: f64,
    transparent: bool,
}

impl Cover {
    /// Without a window to hear of it.
    pub fn configured(&mut self, of: &Of, f: impl FnOnce(&mut Ask)) {
        if self.live.of == *of {
            f(&mut self.live.ask);
        }
    }

    fn scaled(&mut self, of: &Of, density: f64) {
        if self.live.of == *of {
            self.density = density;
        }
    }
}

/// Only discard a list if no command can paint. In particular a shadow or an
/// effect can draw outside an otherwise transparent item.
fn invisible(list: &DisplayList) -> bool {
    use dux_scene::{Cmd, Paint};
    let mut hidden = 0;
    for cmd in &list.cmds {
        match cmd {
            Cmd::Save { opacity, .. } if hidden > 0 || *opacity == 0.0 => hidden += 1,
            Cmd::Restore if hidden > 0 => hidden -= 1,
            _ if hidden > 0 => {}
            Cmd::Save { .. } | Cmd::Restore | Cmd::PushClip(_) | Cmd::PopClip | Cmd::Texture(_) => {}
            Cmd::Child { opacity: 0.0, .. } => {}
            Cmd::List(l) | Cmd::Child { list: l, .. } | Cmd::Group(l) if invisible(l) => {}
            Cmd::Rect(r)
                if matches!(&r.fill, Paint::Solid(c) if c.a == 0.0) && (r.border == 0.0 || r.border_color.a == 0.0) => {
            }
            Cmd::Boxes(all) if all.iter().all(|b| b.1.a == 0.0) => {}
            Cmd::Shadow(s) if s.color.a == 0.0 => {}
            _ => return false,
        }
    }
    true
}

struct Live {
    /// A missing configure or failed first draw must not strand background services.
    first_until: Option<Instant>,
    of: Of,
    drawn: Option<Drawn>,
    /// None once the window has been still for a while.
    canvas: Canvas,
    still: Still,
    /// Waiting for delivery alongside the viewport and regions.
    pixel: Option<WlBuffer>,
    on_pixel: bool,
    clear: bool,
    /// `Offscreen::times_lost` when it was last drawn.
    made: u64,
    /// The size of its last frame.
    pixels: (u32, u32),
    kept: Kept,
    role: Role,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    blur: Option<Blur>,
    input: Option<Vec<[i32; 4]>>,
    opaque: Vec<[i32; 4]>,
    blurred: Vec<[i32; 4]>,
    awake: Option<ZwpIdleInhibitorV1>,
    shortcuts: Option<ZwpKeyboardShortcutsInhibitorV1>,
    surface: WlSurface,
    keep_surface: bool,
    /// The logical size and the integer scale the compositor last heard of.
    told: (Size, i32),
    outputs: Vec<u32>,
    ask: Ask,
    /// A size a lock asked for, agreed to with the first frame of it: wlroots ends the connection over a commit of any
    /// other size after that.
    owes: Option<(u32, Size)>,
    /// Sway repeats unchanged sizes on every other layer change. Only the last serial matters at commit.
    layer_ack: Option<(u32, u8)>,
    placement: Option<(role::LayerState, role::LayerState)>,
    /// It had its first commit.
    begun: bool,
    /// The first configure came. Nothing may be drawn before it.
    agreed: bool,
    /// A configure came before the last one was answered. The compositor may wait for a commit with it.
    superseded: bool,
    /// Layer setters and size limits are double buffered. Flush once when no picture carries them.
    pending: bool,
    /// Consecutive animation ticks since the last picture or question paced without a compositor callback.
    paced_locally: u8,
    /// Those that haven't come. Some compositors drop them with their surface, and libwayland keeps them until told.
    callbacks: Vec<WlCallback>,
    activated: bool,
    /// How many pictures the compositor hasn't said were seen or dropped.
    unreported: u32,
    /// It hasn't said either of any.
    unseen: bool,
    /// The compositor has done with it, whatever the program does.
    over: bool,
}

impl Live {
    fn prepare_commit(&mut self) {
        if let (Some((old, new)), Role::Layer(layer)) = (self.placement.take(), &self.role) {
            new.send(layer, Some(old));
        }
        if let Some((serial, _)) = self.layer_ack.take() {
            self.role.ack(serial);
        }
    }

    fn commit(&mut self) {
        self.prepare_commit();
        self.surface.commit();
    }

    /// One pixel that the viewport stretches: clear, or black with `Xrgb8888`.
    fn pixel(link: &Link, format: Format) -> Option<WlBuffer> {
        let saved = match format {
            Format::Argb8888 => &link.clear_pixel,
            Format::Xrgb8888 => &link.black_pixel,
            _ => unreachable!(),
        };
        if let Some(pixel) = saved.get() {
            return Some(pixel.clone());
        }
        let shm = link.shm.as_ref()?;
        let fd = rustix::fs::memfd_create("dux-layer", rustix::fs::MemfdFlags::CLOEXEC).ok()?;
        rustix::fs::ftruncate(&fd, 4).ok()?;
        let pool = shm.create_pool(fd.as_fd(), 4, &link.qh, ());
        let pixel = pool.create_buffer(0, 1, 1, 4, format, &link.qh, ());
        pool.destroy();
        _ = saved.set(pixel.clone());
        Some(pixel)
    }

    fn show_pixel(&mut self, pixel: WlBuffer) {
        self.surface.attach(Some(&pixel), 0, 0);
        self.surface.damage_buffer(0, 0, 1, 1);
        self.commit();
        self.on_pixel = true;
        self.pending = false;
    }

    fn apply_input(&mut self, link: &Link, input: Option<Vec<[i32; 4]>>) -> bool {
        if self.input == input {
            return false;
        }
        let region = input.as_deref().map(|boxes| link.region(boxes));
        self.surface.set_input_region(region.as_ref());
        if let Some(region) = region {
            region.destroy();
        }
        self.input = input;
        true
    }

    fn take_keyboard(&mut self, link: &Link, size: Size, mask: Option<Vec<[i32; 4]>>) {
        let format = if matches!(self.role, Role::Lock(..)) { Format::Xrgb8888 } else { Format::Argb8888 };
        let Some(viewport) = self.viewport.clone() else { return };
        let Some(pixel) = Self::pixel(link, format) else { return };
        if let Some((serial, _)) = self.owes.take() {
            self.role.ack(serial);
        }
        self.apply_input(link, mask);
        viewport.set_destination(size.w as i32, size.h as i32);
        self.told.0 = size;
        self.show_pixel(pixel);
        _ = link.conn.flush();
    }

    fn begin(&mut self) {
        self.surface.commit();
        self.begun = true;
    }

    /// Whether the picture after the first has nothing to go into yet.
    fn lacks_next_canvas(&self) -> bool {
        self.still.is_first_shown() && matches!(self.canvas, Canvas::None)
    }

    /// Gives back an image that was drawn and not delivered. It wouldn't survive another canvas.
    fn drop_unshown(&mut self) {
        let first = self.still.drop_first();
        if self.drawn.take().is_some_and(|d| d.target.is_some()) || first {
            self.kept.forget_images();
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.still.end();
        if let Some(b) = self.surface.backend().upgrade() {
            self.callbacks.iter().for_each(|c| _ = b.destroy_object(&c.id()));
        }
        if let Some(b) = &self.blur {
            b.destroy();
        }
        if let Some(a) = &self.awake {
            a.destroy();
        }
        if let Some(s) = &self.shortcuts {
            s.destroy();
        }
        self.role.destroy();
        if let Some(f) = &self.fractional {
            f.destroy();
        }
        if let Some(v) = &self.viewport {
            v.destroy();
        }
        if self.keep_surface {
            if self.told.1 != 1 {
                self.surface.set_buffer_scale(1);
            }
            // The next life only sends regions that differ from none.
            if self.input.is_some() {
                self.surface.set_input_region(None);
            }
            if !self.opaque.is_empty() {
                self.surface.set_opaque_region(None);
            }
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            return;
        }
        let image = self.drawn.take().and_then(|d| d.target?.take());
        leaving::let_go(image, std::mem::take(&mut self.canvas), self.surface.clone());
    }
}

pub(crate) struct WlWindow {
    id: u64,
    platform: Weak<RunePlatform>,
    pub handler: Rc<dyn WindowHandler>,
    kind: Kind,
    transparent: bool,
    wish: RefCell<Wish>,
    live: RefCell<Option<Live>>,
    spare: RefCell<Option<Box<Spare>>>,
    lives: Cell<u64>,
    /// A popup or dialog that shows once its parent does.
    waits: Cell<bool>,
    /// A popup that took the keyboard and the pointer.
    grabbed: Cell<bool>,
    /// The size a popup or a layer asked for, and since when. Frames for it wait for the answer.
    asked: Cell<Option<(Size, Instant)>>,
    /// The last frame is one that waits.
    held: Cell<bool>,
    /// There is a canvas for it now.
    ready: Cell<bool>,
    /// Where the compositor last put the popup.
    placed: Cell<Option<Place>>,
    /// Where a popup is on the surface of its parent, as the compositor placed it.
    offset: Cell<Point>,
    told_at: Cell<Point>,
    /// Its first frame is on the way to the screen.
    mapped: Cell<bool>,
    closed: Cell<bool>,

    size: Cell<Size>,
    /// To go back to from a size the compositor set.
    floating: Cell<Size>,
    /// What the compositor last gave the whole surface, in its units, and what that is in ours.
    given: Cell<(Size, Size)>,
    /// Device pixels to one of the compositor's units.
    density: Cell<f64>,
    state: Cell<WindowState>,
    /// What the program last asked for or was told.
    believed: Cell<WindowState>,
    screen: Cell<Option<u64>>,
    active: Cell<bool>,
    /// Draws its own title bar.
    framed: Cell<bool>,
    hover: Cell<Option<Part>>,
    cursor: Cell<CursorShape>,
    /// How many want the screens to stay on for it.
    awake: Cell<u32>,
    /// Who wants the compositor's shortcuts for it.
    pub shortcuts: Heard<dyn Fn(bool)>,
    has_shortcuts: Cell<bool>,
    /// While text is edited in it.
    ime: RefCell<Option<ImeState>>,
    access: RefCell<Option<Access>>,

    /// The handler wants to be asked for a frame.
    wanted: Cell<bool>,
    /// The last frame has to be drawn again.
    repaint: Cell<bool>,
    /// Since when the compositor owes the word that a new frame makes sense.
    waiting: Cell<Option<Instant>>,
    /// How many frames it owes that for.
    owed: Cell<u32>,
    /// When that word last came.
    shown: Cell<Option<Instant>>,
    /// When it last drew something else than it showed.
    changed: Cell<Option<Instant>>,
    /// No earlier than this, after the handler had nothing new.
    not_before: Cell<Option<Instant>>,
    /// Nor than this while only an animation that changes no picture asks.
    unseen_until: Cell<Option<Instant>>,
    /// Something else asked before that, and is drawn at once. Only every other time, or a handler of frameSwapped that
    /// always asks would keep it busy.
    hurried: Cell<bool>,
    /// How many times in a row the GPU had no image for it.
    misses: Cell<u32>,
    /// The last frame that was seen, and the time between two.
    seen: Cell<Option<(Instant, Duration)>>,
    due: Cell<Option<Instant>>,
    last: RefCell<Option<Frame>>,
    /// The external textures it shows.
    external: RefCell<BTreeSet<u64>>,
    /// Its regions changed since the compositor heard of them.
    regions: Cell<bool>,
    /// When its images may go if nothing new is drawn, and how long that is after a frame. `None` where they can't.
    rests: Cell<Option<Instant>>,
    calm: Cell<Option<Duration>>,
}

impl std::fmt::Debug for WlWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WlWindow").field("id", &self.id).field("size", &self.size.get()).finish_non_exhaustive()
    }
}

impl WlWindow {
    pub fn open(
        platform: &Rc<RunePlatform>,
        id: u64,
        spec: WindowSpec,
        handler: Rc<dyn WindowHandler>,
    ) -> Result<Rc<Self>, String> {
        let link = platform.link().ok_or("windows open once the event loop runs")?;
        let kind = match spec.role {
            WindowRole::Lock { screen } => Kind::Lock { screen },
            WindowRole::Layer(_) if link.layers.is_none() => return Err("the compositor has no layer shell".into()),
            WindowRole::Layer(layer) => Kind::Layer(RefCell::new(layer)),
            _ if link.wm.is_none() => return Err("the compositor has no xdg_wm_base".into()),
            WindowRole::Toplevel { parent } => Kind::Toplevel { parent: parent.map(|p| p.id()) },
            WindowRole::Popup { parent, anchor, grab, press } => {
                let parent = platform.window(parent.id()).ok_or("the popup's parent is closed")?;
                let grab = Cell::new((grab, press));
                Kind::Popup { parent: Rc::downgrade(&parent), anchor: Cell::new(anchor), grab }
            }
        };
        let size = match spec.size {
            s if s == Size::default() && matches!(kind, Kind::Toplevel { .. }) => UNSIZED,
            s => Size::new(s.w.max(1.0), s.h.max(1.0)),
        };
        let app_id = if spec.app_id.is_empty() { platform.app_id.borrow().clone() } else { spec.app_id };
        Ok(Rc::new(Self {
            id,
            platform: Rc::downgrade(platform),
            handler,
            transparent: spec.transparent,
            wish: RefCell::new(Wish {
                title: spec.title,
                app_id,
                min: spec.min,
                max: spec.max,
                state: spec.state,
                decorations: spec.decorations && spec.flags & FRAMELESS == 0,
                own_frame: spec.own_frame,
                screen: spec.screen,
                input: None,
                opaque: None,
                blur: None,
            }),
            kind,
            live: RefCell::default(),
            spare: RefCell::default(),
            lives: Cell::new(0),
            waits: Cell::new(false),
            grabbed: Cell::new(false),
            asked: Cell::new(None),
            held: Cell::new(false),
            ready: Cell::new(false),
            placed: Cell::new(None),
            offset: Cell::default(),
            told_at: Cell::default(),
            mapped: Cell::new(false),
            closed: Cell::new(false),
            size: Cell::new(size),
            floating: Cell::new(size),
            given: Cell::default(),
            density: Cell::new(platform.density(spec.screen)),
            state: Cell::default(),
            believed: Cell::new(spec.state),
            screen: Cell::new(None),
            active: Cell::new(false),
            framed: Cell::new(false),
            hover: Cell::new(None),
            cursor: Cell::default(),
            awake: Cell::new(0),
            shortcuts: Heard::default(),
            has_shortcuts: Cell::new(false),
            ime: RefCell::default(),
            access: RefCell::default(),
            wanted: Cell::new(true),
            repaint: Cell::new(false),
            waiting: Cell::new(None),
            owed: Cell::new(0),
            shown: Cell::new(None),
            changed: Cell::new(None),
            not_before: Cell::new(None),
            unseen_until: Cell::new(None),
            hurried: Cell::new(false),
            misses: Cell::new(0),
            seen: Cell::new(None),
            due: Cell::new(None),
            last: RefCell::default(),
            external: RefCell::default(),
            regions: Cell::new(false),
            rests: Cell::new(None),
            calm: Cell::new(Some(still::CALM)),
        }))
    }

    fn with<R>(&self, f: impl FnOnce(&mut Live, &Link) -> R) -> Option<R> {
        let link = self.platform.upgrade()?.link()?;
        self.live.borrow_mut().as_mut().map(|live| f(live, &link))
    }

    pub fn top<R>(&self, f: impl FnOnce(&XdgToplevel) -> R) -> Option<R> {
        self.with(|live, _| match &live.role {
            Role::Toplevel { top, .. } => Some(f(top)),
            _ => None,
        })?
    }

    fn missing(&self, what: &str) {
        if let Some(p) = self.platform.upgrade() {
            p.missing(what);
        }
    }

    fn surface_for(&self, link: &Link, of: Of) -> (WlSurface, Canvas) {
        let spare = self.spare.take();
        let Some(mut spare) = spare.filter(|s| s.detached && s.until > Instant::now()) else {
            return (link.compositor.create_surface(&link.qh, Mutex::new(of)), Canvas::None);
        };
        *spare.surface.data::<Mutex<Of>>().unwrap().lock().unwrap() = of;
        (spare.surface.clone(), std::mem::take(&mut spare.canvas))
    }

    /// Makes the compositor's side of the window. The first frame waits for its configure.
    fn realize(&self) -> Result<(), String> {
        let platform = self.platform.upgrade().ok_or("the platform is gone")?;
        let link = platform.link().ok_or("the event loop has ended")?;
        if let Some((lock, screen)) = self.lock(&platform) {
            let before = platform.windows().iter().find(|w| w.covers(&lock, screen)).cloned();
            if let Some(w) = before.filter(|w| w.withdraw()) {
                w.later(WindowEvent::Hidden);
            }
            if let Some(cover) = lock.take_cover(screen) {
                self.take_over(cover);
                return Ok(());
            }
        }
        let of = Of { window: self.id, life: self.lives.get() + 1 };
        self.lives.set(of.life);
        let wish = self.wish.borrow();
        let qh = &link.qh;
        let (surface, mut canvas) = self.surface_for(&link, of);
        if platform.modes().get().is_none() && !(self.transparent && link.viewporter.is_some() && link.shm.is_some()) {
            // The first asks the compositor much, which it can do before it says how large the window is.
            // Without a GPU the window still opens, and is drawn once there is one: nobody could unlock what a lock
            // never covers.
            match platform.draw.with(|p| self.kit(&platform, &link, &p.gpu, &surface)) {
                Ok(kit) => canvas.begin(kit, None),
                Err(e) => platform.complain(&e),
            }
        }
        let role = match self.take_role(&platform, &link, &surface, &wish, of) {
            Ok(role) => role,
            Err(e) => {
                leaving::let_go(None, canvas, surface);
                return Err(e);
            }
        };
        // Without fractions the integer scale of the surface does the same.
        let fractional = link.fractional.as_ref().filter(|_| link.viewporter.is_some());
        let fractional = fractional.map(|m| m.get_fractional_scale(&surface, qh, of));
        let viewport = link.viewporter.as_ref().map(|v| v.get_viewport(&surface, qh, ()));
        *self.live.borrow_mut() = Some(Live {
            first_until: None,
            of,
            canvas,
            still: Still::default(),
            pixel: None,
            on_pixel: false,
            clear: false,
            made: platform.draw.times_lost(),
            pixels: (0, 0),
            kept: Kept::default(),
            role,
            viewport,
            fractional,
            blur: None,
            input: None,
            opaque: Vec::new(),
            blurred: Vec::new(),
            awake: None,
            drawn: None,
            shortcuts: None,
            surface,
            keep_surface: false,
            told: (Size::default(), 1),
            outputs: Vec::new(),
            ask: Ask::default(),
            owes: None,
            layer_ack: None,
            placement: None,
            begun: false,
            agreed: false,
            superseded: false,
            pending: false,
            paced_locally: 0,
            callbacks: Vec::new(),
            activated: false,
            unreported: 0,
            unseen: true,
            over: false,
        });
        drop(wish);
        self.apply_limits();
        if matches!(self.kind, Kind::Layer(_)) {
            // A layer cannot take input before it has a buffer. Its configure can change the mask.
            self.regions.set(true);
        } else {
            self.apply_regions();
        }
        self.inhibit();
        let on_layer = self.popup_parent().is_some_and(|p| matches!(p.kind, Kind::Layer(_)));
        self.with(|live, link| {
            match live.role {
                // It is configured by itself, and an empty commit would be an error.
                Role::Lock(..) => {}
                // The compositor may have closed the panel already, and ends the connection over a popup without a
                // parent. It says so ahead of the answer to this.
                Role::Popup { .. } if on_layer => _ = link.conn.display().sync(&link.qh, Settled(live.of)),
                _ => live.begin(),
            }
            if self.takes_keyboard() {
                self.request_keyboard(link);
            }
            live.first_until = Some(Instant::now() + Duration::from_secs(1));
        });
        Ok(())
    }

    /// The lock this covers a screen for.
    fn lock(&self, platform: &RunePlatform) -> Option<(Rc<Lock>, u64)> {
        let Kind::Lock { screen } = self.kind else { return None };
        platform.output(Some(screen))?;
        Some((platform.desk.lock.borrow().clone()?, screen))
    }

    fn covers(&self, lock: &Lock, screen: u64) -> bool {
        matches!(self.kind, Kind::Lock { screen: s } if s == screen)
            && self.live.borrow().as_ref().is_some_and(|live| lock.made(&live.role))
    }

    fn take_over(&self, mut cover: Cover) {
        self.lives.update(|n| n + 1);
        if cover.transparent != self.transparent {
            cover.live.canvas.wear();
        }
        self.given.set(cover.given);
        if self.size.replace(cover.size) != cover.size {
            self.later(WindowEvent::Resized(cover.size));
        }
        if self.density.replace(cover.density) != cover.density {
            self.later(WindowEvent::ScaleChanged(self.scale()));
        }
        *self.live.borrow_mut() = Some(cover.live);
        self.repaint.set(true);
        self.apply_regions();
    }

    fn kit(&self, platform: &RunePlatform, link: &Link, gpu: &Gpu, surface: &WlSurface) -> Kit {
        Kit {
            instance: gpu.instance.clone(),
            adapter: gpu.adapter.clone(),
            device: gpu.device.clone(),
            conn: link.conn.clone(),
            surface: surface.clone(),
            transparent: self.transparent,
            modes: platform.modes(),
            made: platform.draw.times_lost(),
            wake: platform.wake.clone(),
        }
    }

    /// Whether a canvas just made lets this window draw its first picture now.
    pub fn take_up(&self) -> bool {
        let made = self.with(|live, _| {
            let made = live.canvas.take_up()?;
            live.kept.forget_images();
            let ahead = live.still.is_first_shown() && self.waits(live);
            Some((made, live.agreed && !ahead))
        });
        let Some((result, draws)) = made.flatten() else { return false };
        if let Err(e) = result {
            self.try_later();
            if let Some(platform) = self.platform.upgrade() {
                platform.complain(&e);
            }
            return false;
        }
        self.ready.set(draws);
        let now = Instant::now();
        !self.mapped.get() && self.opens_until().is_some() && self.next(now).is_some_and(|at| at <= now)
    }

    fn try_later(&self) {
        self.repaint.set(true);
        let misses = self.misses.replace(self.misses.get().saturating_add(1));
        self.not_before.set(Some(Instant::now() + pause(self.refresh(), misses)));
    }

    fn take_role(
        &self,
        platform: &RunePlatform,
        link: &Link,
        surface: &WlSurface,
        wish: &Wish,
        of: Of,
    ) -> Result<Role, String> {
        let qh = &link.qh;
        let parent = match &self.kind {
            Kind::Toplevel { parent } => parent,
            Kind::Layer(spec) => {
                let shell = link.layers.as_ref().ok_or("no layer shell")?;
                let spec = spec.borrow();
                let layer = role::make_layer(link, shell, surface, platform.output(wish.screen).as_ref(), &spec, of);
                role::LayerState::new(&layer, &spec, self.floating.get()).send(&layer, None);
                return Ok(Role::Layer(layer));
            }
            Kind::Lock { screen } => {
                let lock = platform.desk.lock.borrow().clone().ok_or("the session isn't locked")?;
                let output = platform.output(Some(*screen)).ok_or("its screen is gone")?;
                return Ok(lock.surface(link, surface, &output, of));
            }
            Kind::Popup { parent, grab, .. } => {
                let parent = parent.upgrade().ok_or("its parent is gone")?;
                let place = self.place().ok_or("its parent is gone")?;
                self.placed.set(Some(place));
                self.offset.set(place.corner());
                let seat = platform.seat();
                let serial = |s: &Seat| match grab.get().1 {
                    None => s.last_press.get().map(|last| last.serial).or(s.serial.get()),
                    Some(_) if self.disturbs_a_grab(platform) => None,
                    Some(press) => s.last_press.get().filter(|last| last.number == press).map(|last| last.serial),
                };
                let grab = seat.as_ref().filter(|_| self.may_grab()).and_then(|s| Some((&s.wl, serial(s)?)));
                self.grabbed.set(grab.is_some());
                let made = parent.with(|p, _| role::make_popup(link, surface, &p.role, &place, grab, of));
                return made.flatten().ok_or("its parent doesn't show".into());
            }
        };
        let shell = link.wm.as_ref().ok_or("no xdg_wm_base")?.get_xdg_surface(surface, qh, of);
        let top = shell.get_toplevel(qh, of);
        top.set_title(wish.title.clone());
        top.set_app_id(wish.app_id.clone());
        if let Some(parent) = parent.and_then(|id| platform.window(id)) {
            parent.top(|p| top.set_parent(Some(p)));
        }
        let decoration = link.decorations.as_ref().map(|m| m.get_toplevel_decoration(&top, qh, of));
        if let Some(d) = &decoration {
            d.set_mode(if wish.decorations { Mode::ServerSide } else { Mode::ClientSide });
        }
        self.framed.set(wish.frames_itself() && decoration.is_none());
        match wish.state {
            WindowState::Maximized => top.set_maximized(),
            WindowState::Fullscreen => top.set_fullscreen(platform.output(wish.screen).as_ref()),
            WindowState::Minimized => top.set_minimized(),
            WindowState::Normal => {}
        }
        activation::opened(platform, link, surface);
        Ok(Role::Toplevel { shell, top, decoration })
    }

    /// Takes the window off the screen, with what the compositor holds of it.
    fn withdraw(&self) -> bool {
        // The compositor insists that popups go before what they opened from.
        if let Some(p) = self.platform.upgrade() {
            // Cancel pending descendants before a quick re-open can adopt them.
            for child in p.windows().iter() {
                if child.waits.get()
                    && matches!(child.kind, Kind::Toplevel { parent: Some(id) } if id == self.id)
                    && child.withdraw()
                {
                    child.later(WindowEvent::Hidden);
                }
            }
            for popup in p.popups_of(self) {
                if popup.take_down() {
                    popup.later(WindowEvent::Hidden);
                }
            }
        }
        self.take_down()
    }

    fn retire(&self, mut live: Live) {
        let lock = self.platform.upgrade().and_then(|p| self.lock(&p));
        if let Some((lock, screen)) = lock.filter(|(lock, _)| lock.made(&live.role)) {
            live.drawn = None;
            let (size, given, density) = (self.size.get(), self.given.get(), self.density.get());
            return lock.keep_cover(Cover { screen, live, size, given, density, transparent: self.transparent });
        }
        if self.closed.get()
            || !self.mapped.get()
            || live.over
            || live.drawn.is_some()
            || !matches!(live.role, Role::Toplevel { .. })
            // KDE's blur stays with the surface.
            || matches!(live.blur, Some(blur::Blur::Kde(_)))
            || !live.canvas.outlives_a_role()
        {
            return;
        }
        let Some(link) = self.platform.upgrade().and_then(|p| p.link()) else { return };
        let of = live.of;
        live.keep_surface = true;
        self.spare.replace(Some(Box::new(Spare {
            surface: live.surface.clone(),
            canvas: std::mem::take(&mut live.canvas),
            of,
            detached: false,
            until: Instant::now() + Duration::from_millis(250),
        })));
        drop(live);
        // Input queued before the unmap must still see the previous life.
        link.conn.display().sync(&link.qh, Detached(of));
    }

    fn take_down(&self) -> bool {
        self.uncover();
        let pending = self.waits.replace(false);
        for c in [&self.grabbed, &self.held, &self.ready] {
            c.set(false);
        }
        self.asked.set(None);
        self.placed.set(None);
        let live = self.live.borrow_mut().take();
        let was = pending || live.is_some();
        if let Some(live) = live {
            self.retire(live);
        }
        for c in
            [&self.waiting, &self.shown, &self.changed, &self.not_before, &self.unseen_until, &self.due, &self.rests]
        {
            c.set(None);
        }
        self.owed.set(0);
        self.mapped.set(false);
        self.seen.set(None);
        self.screen.set(None);
        if self.has_shortcuts.replace(false) {
            for heard in self.shortcuts.all() {
                self.queue(|_| Later::Call(Box::new(move || heard(false))));
            }
        }
        if self.active.replace(false) {
            self.later(WindowEvent::ActiveChanged(false));
        }
        was
    }

    fn insets(&self) -> Insets {
        if self.framed.get() { frame::insets(self.state.get()) } else { Insets::default() }
    }

    /// Where the content starts within the surface.
    pub fn origin(&self) -> Point {
        let i = self.insets();
        Point::new(i.left, i.top)
    }

    fn outer(&self, inner: Size) -> Size {
        let i = self.insets();
        Size::new(inner.w + i.left + i.right, inner.h + i.top + i.bottom)
    }

    fn apply_limits(&self) {
        let wish = self.wish.borrow();
        let (min, max) = (self.outer(wish.min), self.outer(wish.max));
        let k = units::zoom();
        let side = |v: f64, bounded: bool| {
            if bounded && v * k < f64::from(i32::MAX) { (v * k).ceil().max(0.0) as i32 } else { 0 }
        };
        self.top(|top| {
            top.set_min_size(side(min.w, wish.min.w > 0.0), side(min.h, wish.min.h > 0.0));
            top.set_max_size(side(max.w, max.w.is_finite()), side(max.h, max.h.is_finite()));
        });
    }

    /// Goes out with the next frame, as one that is animated changes many times until then.
    fn set_region(&self, which: impl FnOnce(&mut Wish) -> &mut Option<Vec<Rect>>, region: Option<Vec<Rect>>) {
        let mut wish = self.wish.borrow_mut();
        let old = which(&mut wish);
        if *old != region {
            *old = region;
            self.regions.set(true);
        }
    }

    // Compare what the compositor sees, including the frame offset and outward rounding.
    fn region_boxes(&self, rects: &[Rect]) -> Vec<[i32; 4]> {
        let o = self.origin();
        rects
            .iter()
            .filter(|r| !r.is_empty())
            .map(|r| {
                let r = units::times(r.translate(o.x, o.y), units::zoom());
                let (x, y) = (r.x.floor(), r.y.floor());
                [x as i32, y as i32, (r.right().ceil() - x) as i32, (r.bottom().ceil() - y) as i32]
            })
            .collect()
    }

    fn apply_regions(&self) -> bool {
        self.regions.set(false);
        let boxes = |r: &Vec<Rect>| self.region_boxes(r);
        let wish = self.wish.borrow();
        self.with(|live, link| {
            // A null input region covers the surface. An empty one takes no input.
            let input = wish.input.as_ref().filter(|_| !self.framed.get()).map(boxes);
            let opaque = wish.opaque.as_ref().map(boxes).unwrap_or_default();
            let blurred = wish
                .blur
                .as_ref()
                .filter(|_| link.blur.is_some() || link.kde_blur.is_some())
                .map(boxes)
                .unwrap_or_default();
            let mut changed = live.apply_input(link, input);
            if opaque != live.opaque {
                let r = (!opaque.is_empty()).then(|| link.region(&opaque));
                live.surface.set_opaque_region(r.as_ref());
                if let Some(r) = r {
                    r.destroy();
                }
                live.opaque = opaque;
                changed = true;
            }
            if blurred != live.blurred {
                blur::apply(link, &live.surface, &mut live.blur, &blurred);
                live.blurred = blurred;
                changed = true;
            }
            changed
        })
        .unwrap_or(false)
    }

    /// Changes to the surface that no new frame carries take a commit of their own.
    fn commit(&self) {
        if self.mapped.get() {
            // Or a size that was agreed to comes ahead of its frame.
            self.with(|live, _| {
                if !live.canvas.is_making() {
                    self.queue_commit(live);
                }
            });
        }
    }

    fn queue_commit(&self, live: &mut Live) {
        if let Some(p) = self.platform.upgrade() {
            p.state_changed.set(true);
        }
        live.pending = true;
    }

    pub(super) fn refresh_grid(&self) -> Option<Grid> {
        self.seen.get().map(|(seen, _)| Grid { seen, refresh: self.refresh() })
    }

    fn refresh(&self) -> Duration {
        let seen = self.seen.get().map(|s| s.1);
        let guess = || self.platform.upgrade().map(|p| p.pace.known());
        let known = |r: &Duration| !r.is_zero();
        seen.filter(known).or_else(|| guess().filter(known)).unwrap_or(crate::budget::REFRESH)
    }

    pub(super) fn first_until(&self) -> Option<Instant> {
        self.live.borrow().as_ref()?.first_until
    }

    /// Until when its first picture may still come.
    pub(super) fn opens_until(&self) -> Option<Instant> {
        let live = self.live.borrow();
        live.as_ref().filter(|live| live.drawn.is_none())?.first_until
    }

    /// The opaque keyboard buffer isn't the lock picture. Once a scene exists, how long its target and, where
    /// supported, its first presentation feedback may take before anything else runs. A busy or slow GPU can need a
    /// good part of a second to make the target, but does. A powered-off output may never report.
    pub(super) fn lock_picture_pending(&self) -> Option<Duration> {
        let live = self.live.borrow();
        let live = live.as_ref().filter(|live| live.unseen && matches!(self.kind, Kind::Lock { .. }))?;
        if live.unreported > 0 {
            return Some(Duration::from_millis(100));
        }
        let making = live.on_pixel && live.canvas.is_making() && self.last.borrow().is_some();
        making.then_some(Duration::from_secs(1))
    }

    /// Whether there is something to do now, or when there will be.
    pub fn next(&self, now: Instant) -> Option<Instant> {
        let live = self.live.borrow();
        let Some(live) = live.as_ref() else { return self.spare.borrow().as_ref().map(|s| s.until) };
        if live.canvas.is_making() && live.agreed {
            // Also with the next size, or a window that changes all the time never shows any.
            return None;
        }
        if self.ready.get() {
            return Some(now);
        }
        if live.ask.serial.is_some() {
            // The compositor waits for the answer, while it may never ask for a frame of a window nobody sees.
            return Some(self.waiting.get().map_or(now, |since| since + self.refresh() * 2));
        }
        if let Some((_, since)) = self.asked.get().filter(|_| live.agreed) {
            return Some(since + PATIENCE);
        }
        if !live.agreed || live.drawn.is_some() {
            return None;
        }
        if !self.is_due(live) {
            return (self.regions.get() && self.mapped.get()).then_some(now);
        }
        if self.waits(live) {
            return live.lacks_next_canvas().then(|| self.not_before.get().unwrap_or(now));
        }
        if let Some(at) = self.unseen_until.get().filter(|_| !self.repaint.get()) {
            return Some(at);
        }
        let at = self.not_before.get().filter(|at| !self.refreshed_since(live, *at - self.refresh()));
        Some(at.unwrap_or(now))
    }

    /// Whether it was moving at `then` and a frame of that is due by now.
    pub fn was_moving(&self, then: Instant) -> bool {
        let now = Instant::now();
        was_moving(self.changed.get(), then, self.refresh()) && self.next(now).is_some_and(|at| at <= now)
    }

    fn is_due(&self, live: &Live) -> bool {
        self.wanted.get() || self.repaint.get() || self.outlived(live)
    }

    /// Whether what it shows was drawn by a GPU that was lost since, and may be gone from its memory.
    fn outlived(&self, live: &Live) -> bool {
        self.platform.upgrade().is_some_and(|p| p.draw.times_lost() != live.made)
    }

    /// Whether to wait for the compositor to show the last frame.
    ///
    /// One that draws at the first commit after a refresh leaves the other windows for the next refresh. Waiting for
    /// their own frames, two that move would take turns and each get half the rate. So a refresh of any window beside
    /// it lets this one go on too, with no more than two frames on their way.
    fn waits(&self, live: &Live) -> bool {
        let Some(since) = self.waiting.get() else { return false };
        if self.shown.get().is_none() || self.owed.get() > 1 {
            return true;
        }
        !self.refreshed_since(live, since)
    }

    /// Whether the compositor showed a frame of a window on the same outputs.
    fn refreshed_since(&self, live: &Live, since: Instant) -> bool {
        let since = since + self.refresh() / 4;
        self.platform.upgrade().is_some_and(|p| {
            p.windows().iter().any(|w| {
                w.shown.get().is_some_and(|at| at > since)
                    && w.live.borrow().as_ref().is_some_and(|o| o.outputs == live.outputs)
            })
        })
    }

    /// Does what [`WlWindow::next`] said is due.
    pub fn turn(&self) {
        if self.spare.take().is_some() {
            return;
        }
        if self.ready.replace(false) {
            // One of another size would wait again.
            let same = self.last.borrow().as_ref().is_some_and(|f| f.size == self.size.get());
            return if same || self.layer_without_picture() { self.draw(true) } else { self.paint_last() };
        }
        let ask =
            self.with(|live, _| live.ask.serial.is_some().then(|| std::mem::take(&mut live.ask.serial)).flatten());
        if let Some(serial) = ask.flatten() {
            return self.agree(serial);
        }
        let asked = self.asked.take().is_some();
        if self.held.replace(false) {
            return self.paint_last();
        }
        if !asked && self.with(|live, _| self.is_due(live)) == Some(false) {
            if self.apply_regions() {
                self.commit();
            }
            return;
        }
        if !asked && self.with(|live, _| live.lacks_next_canvas() && self.waits(live)) == Some(true) {
            self.first_canvas_ready();
            return;
        }
        self.draw(false);
    }

    /// Takes on what the last configure asked for.
    fn agree(&self, serial: u32) {
        let Some(ask) = self.with(|live, _| live.ask) else { return };
        let of = self.lives.get();
        let first = self.with(|live, _| !std::mem::replace(&mut live.agreed, true)) == Some(true);
        let kept = self.state.get() == WindowState::Minimized && !ask.activated;
        let state = if kept { WindowState::Minimized } else { ask.state };
        let state_changed = self.state.replace(state) != state;
        if state_changed && self.framed.get() {
            self.apply_limits();
            self.apply_regions();
        }
        let i = self.insets();
        let (min, max) = {
            let w = self.wish.borrow();
            (w.min, w.max)
        };
        let side = |asked: i32, taken: f64, own: f64, min: f64, max: f64| match asked {
            0 => own.min(max).max(min).max(1.0),
            n => (units::inside(n, own + taken) - taken).max(1.0),
        };
        let (w, h) = ask.size.unwrap_or_default();
        let own = self.floating.get();
        let size =
            Size::new(side(w, i.left + i.right, own.w, min.w, max.w), side(h, i.top + i.bottom, own.h, min.h, max.h));
        let (ours, side) = (self.outer(size), |n: i32, own: f64| if n == 0 { own } else { n.into() });
        let own = units::outside(ours);
        self.given.set((Size::new(side(w, own.w), side(h, own.h)), ours));
        let resized = self.size.replace(size) != size;
        let fits = self.asked.take().is_some_and(|(s, _)| s == size) && self.held.get();
        self.held.set(false);
        if state == WindowState::Normal && matches!(self.kind, Kind::Toplevel { .. }) {
            self.floating.set(size);
        }
        // A desktop may refuse what it was asked for.
        if self.believed.replace(state) != state || state_changed {
            self.handler.event(WindowEvent::StateChanged(state));
        }
        if resized {
            self.handler.event(WindowEvent::Resized(size));
        }
        let turned = self.with(|live, _| std::mem::replace(&mut live.activated, ask.activated)) == Some(!ask.activated);
        if turned && !self.platform.upgrade().is_some_and(|p| p.has_typed_focus()) {
            self.set_active(ask.activated);
        }
        // The handler may have hidden the window, or even shown it again.
        if self.lives.get() != of {
            return;
        }
        self.with(|live, link| {
            let size = self.given.get().0;
            live.owes = (matches!(live.role, Role::Lock(..)) && live.told.0 != size).then_some((serial, size));
            let skipped = live.layer_ack.take().map_or(0, |(_, n)| n);
            // Drain periodically even on idle layers so the compositor can retire old configures.
            if matches!(live.role, Role::Layer(_))
                && self.mapped.get()
                && !first
                && !resized
                && !state_changed
                && live.told.0 == size
                && skipped < 31
            {
                live.layer_ack = Some((serial, skipped + 1));
            } else if live.owes.is_none() {
                live.role.ack(serial);
            }
            if first && self.takes_keyboard() {
                // Sway picks the surface under a resting pointer on map. Changing an
                // empty region later can leave it on the window behind until motion.
                let mask = match self.kind {
                    Kind::Layer(_) => self.wish.borrow().input.as_deref().map(|r| self.region_boxes(r)),
                    _ => Some(Vec::new()),
                };
                live.take_keyboard(link, size, mask);
                self.regions.set(true);
            }
        });
        if fits && self.asked.get().is_none() {
            self.paint_last();
        } else if first || resized || state_changed {
            self.wanted.set(true);
            self.draw(true);
        }
        // For a configure that changed nothing, or a frame that couldn't be drawn.
        let mapped = self.mapped.get();
        let superseded = self.with(|live, _| std::mem::take(&mut live.superseded)) == Some(true);
        self.with(|live, _| match &live.role {
            _ if live.drawn.is_some() || live.canvas.is_making() => {}
            Role::Lock(..) if !mapped => {}
            // A repeated size needs no commit of its own.
            Role::Layer(..) if mapped && !resized && !state_changed => {}
            // xdg_surface allows multiple acks before the next commit. Don't flush
            // an empty update when the compositor repeats an already displayed size.
            Role::Toplevel { .. }
                if mapped
                    && !first
                    && !fits
                    && !superseded
                    && !turned
                    && !resized
                    && !state_changed
                    && !live.pending
                    && live.told.0 == self.given.get().0 => {}
            _ => {
                live.pending = false;
                live.commit()
            }
        });
    }

    /// The keyboard took it along. What the compositor called activated until then makes no window active again.
    pub fn lose_focus(&self) {
        self.with(|live, _| live.activated = live.ask.activated);
        self.set_active(false);
    }

    pub fn set_active(&self, on: bool) {
        if self.active.replace(on) != on {
            if self.framed.get() {
                self.repaint.set(true);
            }
            self.handler.event(WindowEvent::ActiveChanged(on));
        }
    }

    /// When a frame drawn now is on the screen.
    fn aim(&self, now: Instant) -> Instant {
        let Some((seen, refresh)) = self.seen.get().filter(|s| !s.1.is_zero()) else { return now };
        let outputs = self.with(|live, _| live.outputs.clone()).unwrap_or_default();
        let platform = self.platform.upgrade();
        platform.map_or(now, |p| p.pace.aim(&outputs, Grid { seen, refresh }, self.due.get(), now))
    }

    /// Draws the handler's next frame, or with `again` the last one if there is no new one.
    fn draw(&self, again: bool) {
        let outlived = self.with(|live, _| self.outlived(live)) == Some(true);
        let again = self.repaint.replace(false) || outlived || again;
        let now = Instant::now();
        let life = self.lives.get();
        if self.asked.get().is_some() {
            self.repaint.set(again);
            return;
        }
        // The handler can queue frameSwapped as soon as it gives us a picture.
        if self.is_awaited() && !self.can_open_on_one_buffer() && !self.first_canvas_ready() {
            return;
        }
        self.unseen_until.set(None);
        let mut fresh = None;
        if self.wanted.replace(false) {
            let due = self.aim(now);
            fresh = self.handler.frame(due);
            self.due.set(Some(due));
        }
        if self.lives.get() != life || self.live.borrow().is_none() {
            return;
        }
        self.not_before.set(None);
        if fresh.is_none() && !again {
            if self.wanted.get() {
                self.not_before.set(Some(now + self.refresh()));
            }
            return;
        }
        if let Some(frame) = fresh {
            if !again && self.asked.get().is_none() && self.keep_still(&frame) {
                return;
            }
            *self.last.borrow_mut() = Some(frame);
        }
        // It asked for another size on the way, which this frame is laid out for.
        if self.asked.get().is_some() {
            self.held.set(true);
            return;
        }
        self.paint_last();
    }

    fn paint_last(&self) {
        // A window that shows nothing still has to be there, for its input.
        let empty = || Frame { list: Rc::<DisplayList>::default(), size: self.size.get(), clear: Color::TRANSPARENT };
        let frame = self.last.borrow().clone().unwrap_or_else(empty);
        self.paint(&frame);
    }

    /// `frame` in the title bar and edges we draw ourselves, if so.
    fn with_edges(&self, platform: &RunePlatform, frame: &Frame) -> Option<Frame> {
        self.framed.get().then(|| {
            let wish = self.wish.borrow();
            let look = Look {
                title: &wish.title,
                state: self.state.get(),
                active: self.active.get(),
                dark: platform.looks_dark(),
                hover: self.hover.get(),
            };
            frame::draw(frame, &look, &*platform.draw.text())
        })
    }

    fn logical_size(&self) -> Size {
        let (ours, (given, was)) = (self.outer(self.size.get()), self.given.get());
        let logical = if ours == was { given } else { units::outside(ours) };
        Size::new(logical.w.round().max(1.0), logical.h.round().max(1.0))
    }

    fn buffer_size(&self, logical: Size, max: u32) -> (u32, u32) {
        let pixels = |v: f64| ((v * self.density.get()).round().max(1.0) as u32).min(max);
        (pixels(logical.w), pixels(logical.h))
    }

    fn request_keyboard(&self, link: &Link) {
        _ = link.conn.flush();
        if let Some(platform) = self.platform.upgrade() {
            platform.poll_keyboard.set(true);
        }
    }

    pub fn gave_keyboard_back(&self) -> bool {
        matches!(&self.kind, Kind::Layer(s) if s.borrow().keyboard == 0)
    }

    pub(super) fn takes_keyboard(&self) -> bool {
        match &self.kind {
            Kind::Layer(s) => self.transparent && s.borrow().keyboard == 1,
            Kind::Lock { .. } => {
                self.platform.upgrade().and_then(|p| self.lock(&p)).is_some_and(|(l, _)| l.confirmed())
            }
            _ => false,
        }
    }

    fn layer_without_picture(&self) -> bool {
        // A mapped layer can still be on a single pixel, including after rest.
        matches!(self.kind, Kind::Layer(_))
            && (!self.mapped.get() || self.live.borrow().as_ref().is_some_and(|live| live.on_pixel))
    }

    /// Whether something goes on once this layer's first picture is out.
    fn is_awaited(&self) -> bool {
        self.layer_without_picture() && !self.can_prepare_frame()
    }

    fn can_prepare_frame(&self) -> bool {
        self.transparent
            && self.handler.can_prepare_frame()
            && self.with(|live, link| live.viewport.is_some() && link.shm.is_some()) == Some(true)
    }

    fn first_canvas_ready(&self) -> bool {
        let Some(platform) = self.platform.upgrade() else { return false };
        let Some(link) = platform.link() else { return false };
        let mut live = self.live.borrow_mut();
        let Some(live) = live.as_mut() else { return false };
        let ready = platform.draw.with(|painter| {
            let size = self.buffer_size(self.logical_size(), painter.gpu.max_texture());
            if live.canvas.fit(platform.draw.times_lost(), size).is_some() {
                return true;
            }
            live.drop_unshown();
            live.canvas.begin(self.kit(&platform, &link, &painter.gpu, &live.surface), Some(size));
            false
        });
        match ready {
            Ok(ready) => ready,
            Err(e) => {
                self.try_later();
                platform.complain(&e);
                false
            }
        }
    }

    /// Reuse the current picture unless a new pixel or surface state needs a commit.
    fn unchanged(&self, live: &mut Live, logical: Size, scale: f64) {
        let told = live.told.0 == logical && (live.viewport.is_some() || live.told.1 == scale as i32);
        if live.pixel.is_none()
            && told
            && self.mapped.get()
            && !self.regions.get()
            && (!self.wanted.get() || live.paced_locally < LOCAL_TICKS + UNSEEN_TICKS)
        {
            let now = Instant::now();
            if self.wanted.get() {
                live.paced_locally += 1;
                if live.paced_locally > LOCAL_TICKS && !self.hurried.take() {
                    self.unseen_until.set(Some(now + UNSEEN_TICK));
                }
            }
            // A frameSwapped handler can ask for the next picture after draw returns.
            self.not_before.set(Some(now + self.refresh()));
            return;
        }
        // An obscured window must not keep a timer running: it goes on once the compositor has answered.
        live.paced_locally = live.paced_locally.min(LOCAL_TICKS);
        live.drawn = Some(Drawn { target: None, size: logical, scale, shows: Shows::new() });
    }

    fn paint(&self, frame: &Frame) {
        let Some(platform) = self.platform.upgrade() else { return };
        let Some(link) = platform.link() else { return };
        let framed = self.with_edges(&platform, frame);
        let frame = framed.as_ref().unwrap_or(frame);
        let logical = self.logical_size();
        let scale = self.density.get();
        let opens = self.is_awaited() && self.can_open_on_one_buffer();
        let mut live = self.live.borrow_mut();
        let Some(live) = &mut *live else { return };
        // The lock's opaque keyboard placeholder is not a transparent picture.
        // Leave it and its empty input region alone until the first scene arrives.
        if live.on_pixel && matches!(live.role, Role::Lock(..)) && self.last.borrow().is_none() {
            return;
        }
        live.clear = self.transparent
            && !matches!(live.role, Role::Lock(..))
            && live.viewport.is_some()
            && link.shm.is_some()
            && frame.clear.a == 0.0
            && invisible(&frame.list);
        if live.clear && matches!(live.canvas, Canvas::None) && live.drawn.is_none() {
            if !live.on_pixel {
                live.pixel = Live::pixel(&link, Format::Argb8888);
            }
            if live.on_pixel || live.pixel.is_some() {
                self.external.borrow_mut().clear();
                live.made = platform.draw.times_lost();
                live.still.spoil();
                self.unchanged(live, logical, scale);
                return;
            }
        }
        live.pixel = None;
        if opens {
            let max = platform.draw.with(|painter| painter.gpu.max_texture()).unwrap_or(u32::MAX);
            live.drop_unshown();
            if let Some(shows) = self.open_on_one_buffer(&platform, &link, live, frame, self.buffer_size(logical, max))
            {
                live.drawn = Some(Drawn { target: None, size: logical, scale, shows });
                self.changed.set(Some(Instant::now()));
                return;
            }
        }
        let drawn = platform.draw.with(|painter| {
            let (lost, max) = (platform.draw.times_lost(), painter.gpu.max_texture());
            let size = self.buffer_size(logical, max);
            let anew = live.made != lost || live.pixels != size;
            if live.made != lost {
                live.drawn = None;
                live.kept = Kept::default();
                live.still.excuse();
                live.made = lost;
            }
            live.pixels = size;
            live.drop_unshown();
            if live.canvas.is_making() || anew && live.canvas.fit(lost, size).is_none() {
                live.still.spoil();
                live.canvas.begin(self.kit(&platform, &link, &painter.gpu, &live.surface), Some(size));
                return Ok(Painted::Waits);
            }
            painter.prepare(frame, self.scale(), size);
            painter.compare(&mut live.kept, size, frame.clear);
            self.external.borrow_mut().clone_from(painter.external_used());
            let shows = platform.clients.drawn(&platform, painter);
            if live.kept.is_shown() {
                if shows.is_empty() {
                    self.unchanged(live, logical, scale);
                } else {
                    // The compositor says when the next is worth drawing, as it does for what looks different.
                    live.drawn = Some(Drawn { target: None, size: logical, scale, shows });
                }
                return Ok(Painted::Done(painter.draw_held(None, |_| {})));
            }
            live.still.spoil();
            let Some(ready) = live.canvas.fit(lost, size) else {
                painter.draw_held(None, |_| {});
                live.canvas.begin(self.kit(&platform, &link, &painter.gpu, &live.surface), Some(size));
                return Ok(Painted::Waits);
            };
            use gpu::CurrentSurfaceTexture as T;
            let mut image = T::Timeout;
            if !painter.gpu.held.borrow().is_empty() {
                image = ready.image(Duration::ZERO);
                if matches!(image, T::Timeout) {
                    // The GPU draws the other windows while this one waits.
                    painter.send();
                }
            }
            if matches!(image, T::Timeout) {
                image = ready.image(self.refresh());
            }
            let (target, worn) = match image {
                T::Success(t) => (Some(t), false),
                T::Suboptimal(t) => (Some(t), true),
                // The compositor has all of them still.
                T::Timeout => (None, false),
                T::Outdated => (None, true),
                other => {
                    platform.complain(&format!("the GPU gave no image to draw a window into: {}", why(&other)));
                    (None, true)
                }
            };
            if worn {
                live.canvas.wear();
            }
            let Some(target) = target else {
                painter.draw_held(None, |_| {});
                return Ok(Painted::Missed);
            };
            let view = crate::gpu::view_of(&target);
            let image = crate::gpu::image_of(&target);
            let region = live.kept.draw(image);
            let problems = painter.draw_held(Some((&view, &region)), |e| crate::gpu::hand_over(e, &target));
            let changed = live.kept.show();
            if !changed.covers(size) {
                let rects: Vec<_> = changed.boxes().iter().map(|b| b.map(|v| v as i32)).collect();
                if let Canvas::Ready(r) = &live.canvas {
                    r.target.set_present_rects(&rects);
                }
            }
            let target = Some(crate::gpu::Drawn::new(target, painter.gpu.clone()));
            live.drawn = Some(Drawn { target, size: logical, scale, shows });
            self.changed.set(Some(Instant::now()));
            if painter.restless() {
                self.repaint.set(true);
            }
            Ok(Painted::Done(problems))
        });
        match drawn.and_then(|d| d) {
            Ok(Painted::Done(problems)) => {
                self.misses.set(0);
                problems.iter().for_each(|p| platform.complain(p));
            }
            Ok(Painted::Waits) => {}
            Ok(Painted::Missed) => self.try_later(),
            Err(e) => {
                self.try_later();
                platform.complain(&e)
            }
        }
    }

    /// Shows the frame that was drawn. The windows drawn in one turn do this together, to reach the same refresh.
    pub fn deliver(&self) {
        let Some(link) = self.platform.upgrade().and_then(|p| p.link()) else { return };
        if self.regions.get() && self.with(|live, _| live.drawn.is_some()) == Some(true) {
            self.apply_regions();
        }
        let delivered = self.with(|live, _| {
            let pending = std::mem::take(&mut live.pending) || live.placement.is_some();
            let Some(Drawn { target, size, scale, shows }) = live.drawn.take() else {
                if pending {
                    live.commit();
                }
                return None;
            };
            if let Some((serial, _)) = live.owes.take_if(|(_, owed)| *owed == size) {
                live.role.ack(serial);
            }
            if live.told.0 != size {
                live.told.0 = size;
                if let Some(v) = &live.viewport {
                    v.set_destination(size.w as i32, size.h as i32);
                }
                live.role.set_geometry(size);
            }
            if live.viewport.is_none() && live.told.1 != scale as i32 {
                live.told.1 = scale as i32;
                live.surface.set_buffer_scale(scale as i32);
            }
            if target.is_some() {
                live.paced_locally = 0;
            }
            live.callbacks.push(live.surface.frame(&link.qh, live.of));
            if let Some(p) = &link.presentation {
                p.feedback(&live.surface, &link.qh, live.of);
                live.unreported += 1;
            }
            match target {
                // This commits, unless the GPU was lost on the way.
                Some(t) => {
                    live.on_pixel = false;
                    live.prepare_commit();
                    t.present();
                    if live.canvas.lacks_last() {
                        live.canvas.wear();
                        // It would look as if the next one was there already.
                        live.kept.forget_images();
                        return Some(Err(()));
                    }
                    self.stirred(live, &link);
                }
                None => {
                    if let Some(pixel) = live.pixel.take() {
                        live.still.end();
                        live.show_pixel(pixel);
                    } else if let Some(buffer) = live.still.take_first() {
                        live.surface.attach(Some(&buffer), 0, 0);
                        live.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
                        live.commit();
                        live.on_pixel = false;
                        live.paced_locally = 0;
                        self.rests.set(None);
                    } else {
                        live.commit();
                    }
                }
            }
            Some(Ok(shows))
        });
        let shows = match delivered {
            Some(Some(Ok(shows))) => shows,
            Some(Some(Err(()))) => return self.try_later(),
            _ => return,
        };
        self.waiting.set(Some(Instant::now()));
        self.owed.set(self.owed.get() + 1);
        if let Some(p) = self.platform.upgrade() {
            p.clients.presented(&p, &shows);
        }
        if !self.mapped.replace(true) {
            self.later(WindowEvent::Shown);
            if let Some(p) = self.platform.upgrade() {
                p.presented.set(true);
                if !crate::small::is_small() {
                    p.sentinel.listen(&p.wake.waker());
                }
            }
        }
    }

    /// gamescope can drop the first picture, and takes it from a commit without a new one.
    fn reported(&self, seen: bool) {
        self.with(|live, _| {
            live.unreported = live.unreported.saturating_sub(1);
            if seen {
                live.unseen = false;
            }
            if !live.unseen || live.unreported > 0 {
                return;
            }
            live.unseen = false;
            live.commit();
        });
    }

    /// Repaints the last frame at the next refresh if it shows the external texture.
    pub fn external_changed(&self, id: u64) {
        if self.external.borrow().contains(&id) {
            self.repaint.set(true);
        }
    }

    /// Whether the external texture is in what it shows.
    pub fn shows_external(&self, id: u64) -> bool {
        self.live.borrow().is_some() && self.external.borrow().contains(&id)
    }

    fn set_density(&self, density: f64) {
        if self.density.replace(density) != density {
            self.repaint.set(true);
            self.wanted.set(true);
            self.handler.event(WindowEvent::ScaleChanged(self.scale()));
        }
    }

    /// Follows the outputs the window is on.
    pub fn check_outputs(&self) {
        let Some(platform) = self.platform.upgrade() else { return };
        let Some((on, fractional)) = self.with(|live, _| {
            live.outputs.retain(|o| platform.outputs.borrow().iter().any(|p| p.id == *o));
            (live.outputs.clone(), live.fractional.is_some())
        }) else {
            return;
        };
        if on.is_empty() {
            return;
        }
        // The first it entered, as in Qt.
        let screen = on.first().map(|o| u64::from(*o));
        if self.screen.replace(screen) != screen {
            self.handler.event(WindowEvent::ScreenChanged(screen));
            platform.tell_places();
        }
        if !fractional {
            let outputs = platform.outputs.borrow();
            let scale = outputs.iter().filter(|o| on.contains(&o.id)).map(|o| o.scale()).max().unwrap_or(1);
            drop(outputs);
            self.set_density(scale.into());
        }
    }

    /// Its surface, while it shows.
    pub fn of(&self) -> Option<Of> {
        self.life().filter(|_| self.mapped.get())
    }

    /// Also before its first frame.
    pub fn life(&self) -> Option<Of> {
        self.live.borrow().as_ref().map(|l| l.of)
    }

    pub fn is_life(&self, of: &Of) -> bool {
        self.live.borrow().as_ref().is_some_and(|l| l.of == *of)
    }

    /// Draws the last frame again and tells that all of it changed.
    pub fn show_anew(&self) {
        if self.with(|live, _| live.kept.forget_images()).is_some() {
            self.repaint.set(true);
        }
    }

    pub fn later(&self, event: WindowEvent) {
        self.queue(|me| Later::Window(me, event));
    }

    pub fn settle_access(&self, on: bool) {
        let wants = on && self.mapped.get();
        if wants != self.access.borrow().is_some() {
            let Some(p) = self.platform.upgrade() else { return };
            let made = wants.then(|| Access::new(&p.wake.waker(), self.handler.accessibility().unwrap_or_default()));
            *self.access.borrow_mut() = made;
            if !wants {
                self.handler.accessibility_stopped();
            }
        }
        if let Some(a) = &*self.access.borrow() {
            a.set_focused(self.active.get());
        }
    }

    pub fn hear_access(&self) {
        if let Some(a) = &*self.access.borrow() {
            a.hear(&self.wish.borrow().title).into_iter().for_each(|e| self.later(e));
        }
    }

    fn queue(&self, what: impl FnOnce(Rc<Self>) -> Later) {
        if let Some(p) = self.platform.upgrade()
            && let Some(me) = p.window(self.id)
        {
            p.later(what(me));
        }
    }
}

impl Window for WlWindow {
    fn id(&self) -> u64 {
        self.id
    }

    fn show(&self) {
        if self.closed.get() || self.live.borrow().is_some() {
            return;
        }
        self.wanted.set(true);
        // Some compositors discard set_parent until the parent's first buffer.
        // Keep QML visibility synchronous and defer only the Wayland role.
        let wait = match &self.kind {
            Kind::Popup { parent, .. } => parent.upgrade().is_none_or(|p| !p.mapped.get()),
            Kind::Toplevel { parent: Some(parent) } => self
                .platform
                .upgrade()
                .and_then(|p| p.window(*parent))
                .is_some_and(|p| !p.mapped.get() && (p.waits.get() || p.live.borrow().is_some())),
            _ => false,
        };
        self.waits.set(wait);
        if wait {
            return;
        }
        if let Err(e) = self.realize()
            && let Some(p) = self.platform.upgrade()
        {
            p.complain(&format!("a window can't be shown: {e}"));
        }
    }

    fn hide(&self) {
        if self.withdraw() {
            self.later(WindowEvent::Hidden);
        }
    }

    fn close(&self) {
        if !self.closed.replace(true) {
            self.withdraw();
            self.spare.take();
            self.later(WindowEvent::Closed);
        }
    }

    fn request_frame(&self) {
        self.wanted.set(true);
        if self.unseen_until.take().is_some() {
            self.not_before.set(None);
            self.hurried.set(true);
        }
    }

    fn scale(&self) -> f64 {
        self.density.get() * units::zoom()
    }

    fn size(&self) -> Size {
        self.size.get()
    }

    fn set_size(&self, size: Size) {
        let size = Size::new(size.w.max(1.0), size.h.max(1.0));
        let old = self.floating.replace(size);
        if !matches!(self.kind, Kind::Toplevel { .. }) {
            return self.ask_size(old);
        }
        if matches!(self.state.get(), WindowState::Maximized | WindowState::Fullscreen) {
            return;
        }
        if self.size.replace(size) != size {
            self.wanted.set(true);
            self.repaint.set(true);
            self.later(WindowEvent::Resized(size));
        }
    }

    fn set_limits(&self, min: Size, max: Size) {
        {
            let mut wish = self.wish.borrow_mut();
            (wish.min, wish.max) = (min, max);
        }
        self.apply_limits();
        self.commit();
    }

    /// Wayland doesn't tell a window where it is. As in Qt, it says the corner of its output, and a popup lies from there.
    fn position(&self) -> Option<Point> {
        let Some(parent) = self.popup_parent() else { return self.corner_of_output() };
        let (at, o, by) = (parent.position()?, parent.origin(), self.offset.get());
        Some(Point::new(at.x + by.x - o.x, at.y + by.y - o.y))
    }

    fn set_position(&self, _: Point) {
        self.later(WindowEvent::Moved(self.position().unwrap_or_default()));
    }

    fn set_title(&self, title: &str) {
        self.wish.borrow_mut().title = title.into();
        self.top(|top| top.set_title(title.into()));
        if let Some(a) = &*self.access.borrow() {
            a.update(title);
        }
        if self.framed.get() {
            self.repaint.set(true);
        }
    }

    fn set_state(&self, state: WindowState) {
        if !matches!(self.kind, Kind::Toplevel { .. }) {
            return;
        }
        let screen = {
            let mut wish = self.wish.borrow_mut();
            wish.state = state;
            wish.screen
        };
        self.believed.set(state);
        let now = self.state.get();
        let output = self.platform.upgrade().and_then(|p| p.output(screen));
        self.top(|top| {
            if now == WindowState::Fullscreen && state != WindowState::Fullscreen {
                top.unset_fullscreen();
            }
            if now == WindowState::Maximized && state == WindowState::Normal {
                top.unset_maximized();
            }
            match state {
                WindowState::Maximized => top.set_maximized(),
                WindowState::Fullscreen => top.set_fullscreen(output.as_ref()),
                WindowState::Minimized => top.set_minimized(),
                WindowState::Normal => {}
            }
        });
        // The one state the compositor doesn't confirm.
        if state == WindowState::Minimized {
            self.state.set(state);
        }
    }

    fn set_cursor(&self, cursor: CursorShape) {
        if self.cursor.replace(cursor) == cursor {
            return;
        }
        if let Some(seat) = self.platform.upgrade().and_then(|p| p.seat()).filter(|s| s.pointer.is_over(self)) {
            seat.pointer.show_cursor(self);
        }
    }

    fn activate(&self) {
        let of = self.live.borrow().as_ref().map(|l| l.of);
        if let Some((p, of)) = self.platform.upgrade().zip(of)
            && let Some(link) = p.link()
        {
            activation::ask(&p, &link, of);
        }
    }

    fn start_move(&self) {
        self.with_press(|seat, serial| {
            self.top(|top| top._move(seat, serial));
        });
    }

    fn start_resize(&self, edges: u32) {
        self.with_press(|seat, serial| self.resize_from(seat, serial, edges));
    }

    fn set_decorations(&self, on: bool) {
        let own = {
            let mut wish = self.wish.borrow_mut();
            wish.decorations = on;
            wish.frames_itself()
        };
        let managed = self.with(|live, _| match &live.role {
            Role::Toplevel { decoration: Some(d), .. } => {
                d.set_mode(if on { Mode::ServerSide } else { Mode::ClientSide });
                true
            }
            Role::Toplevel { decoration: None, .. } => false,
            Role::Popup { .. } | Role::Layer(_) | Role::Lock(..) => true,
        });
        if managed == Some(false) {
            self.set_framed(own);
        }
    }

    fn set_input_region(&self, region: Option<Vec<Rect>>) {
        self.set_region(|w| &mut w.input, region);
    }

    fn set_opaque_region(&self, region: Option<Vec<Rect>>) {
        self.set_region(|w| &mut w.opaque, region);
    }

    fn set_blur_region(&self, region: Option<Vec<Rect>>) {
        self.set_region(|w| &mut w.blur, region);
    }

    fn set_screen(&self, screen: Option<u64>) {
        self.wish.borrow_mut().screen = screen;
        if self.live.borrow().is_none()
            && let Some(p) = self.platform.upgrade()
        {
            self.density.set(p.density(screen));
        }
    }

    fn set_layer(&self, spec: &LayerSpec) {
        let Kind::Layer(now) = &self.kind else { return };
        let old = now.replace(spec.clone());
        if old != *spec {
            self.change_layer(&old, self.floating.get());
        }
    }

    fn reposition_popup(&self, to: PopupAnchor, size: Size) {
        let Kind::Popup { anchor, .. } = &self.kind else { return };
        anchor.set(to);
        self.set_size(size);
    }

    fn set_popup_grab(&self, on: bool, press: Option<u64>) {
        if let Kind::Popup { grab, .. } = &self.kind {
            grab.set((on, press))
        }
    }

    fn set_ime(&self, state: Option<ImeState>) {
        *self.ime.borrow_mut() = state;
    }

    fn set_accessibility(&self, tree: Rc<AccessTree>) {
        if let Some(a) = &*self.access.borrow() {
            a.set(tree, &self.wish.borrow().title);
        }
    }

    fn start_drag(&self, drag: DragSpec) {
        let started = self.platform.upgrade().and_then(|p| {
            let (link, seat, me) = (p.link()?, p.seat()?, p.window(self.id)?);
            Some(seat.data.start(&seat, &link, &me, drag))
        });
        if started != Some(true) {
            self.later(WindowEvent::DragFinished(0));
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl WlWindow {
    /// What is at a place on the surface.
    pub fn part(&self, at: Point) -> Part {
        if !self.framed.get() {
            return Part::Content;
        }
        frame::part(at, self.outer(self.size.get()), self.state.get())
    }

    pub fn set_hover(&self, part: Option<Part>) {
        let button = part.filter(|p| matches!(p, Part::Minimize | Part::Maximize | Part::Close));
        if self.hover.replace(button) != button {
            self.repaint.set(true);
        }
    }

    pub fn press_button(&self, part: Part) {
        match part {
            Part::Close => self.handler.event(WindowEvent::CloseRequested),
            Part::Minimize => self.set_state(WindowState::Minimized),
            Part::Maximize => self.toggle_maximized(),
            Part::Content | Part::Bar | Part::Edge(_) => {}
        }
    }

    pub fn toggle_maximized(&self) {
        let maximized = self.state.get() == WindowState::Maximized;
        self.set_state(if maximized { WindowState::Normal } else { WindowState::Maximized });
    }

    pub fn resize_from(&self, seat: &WlSeat, serial: u32, edges: u32) {
        // Wayland numbers them top 1, bottom 2, left 4, right 8.
        let to = (edges & 1) | (edges & 8) >> 2 | (edges & 2) << 1 | (edges & 4) << 1;
        if let Ok(edge) = ResizeEdge::try_from(to) {
            self.top(|top| top.resize(seat, serial, edge));
        }
    }

    /// With the seat and the press that a move or a resize goes on from.
    fn with_press(&self, f: impl FnOnce(&WlSeat, u32)) {
        let seat = self.platform.upgrade().and_then(|p| p.seat());
        if let Some((seat, serial)) = seat.and_then(|s| Some((s.clone(), s.press.get()?))) {
            f(&seat.wl, serial);
        }
    }

    pub fn surface(&self) -> Option<WlSurface> {
        self.live.borrow().as_ref().map(|l| l.surface.clone())
    }

    pub fn cursor(&self) -> CursorShape {
        self.cursor.get()
    }

    pub fn ime(&self) -> Option<ImeState> {
        self.ime.borrow().clone()
    }

    pub fn edits_text(&self) -> bool {
        self.ime.borrow().is_some()
    }

    pub fn is_active(&self) -> bool {
        self.active.get()
    }

    /// Whether it is `other`, or a popup that opened from it.
    pub fn is_in(&self, other: &Self) -> bool {
        self.id == other.id || self.popup_parent().is_some_and(|p| p.is_in(other))
    }

    pub fn end(&self) {
        self.with(|live, _| live.over = true);
        self.handler.event(WindowEvent::CloseRequested);
    }

    fn is_over(&self) -> bool {
        self.live.borrow().as_ref().is_none_or(|l| l.over)
    }

    pub fn popup_parent(&self) -> Option<Rc<Self>> {
        match &self.kind {
            Kind::Popup { parent, .. } => parent.upgrade(),
            _ => None,
        }
    }

    pub fn set_offset(&self, at: Point) {
        self.offset.set(at);
        if let Some(p) = self.platform.upgrade() {
            p.tell_places();
        }
    }

    fn corner_of_output(&self) -> Option<Point> {
        let screen = match self.kind {
            Kind::Lock { screen } => Some(screen),
            _ => self.screen.get().or_else(|| self.wish.borrow().screen),
        };
        let platform = self.platform.upgrade()?;
        let outputs = platform.outputs.borrow();
        let of = |id: u64| outputs.iter().find(|o| u64::from(o.id) == id);
        screen.map_or(outputs.first(), of)?.screen().map(|s| Point::new(s.geometry.x, s.geometry.y))
    }

    /// Who opens a window asks for its place.
    pub fn take_place(&self) {
        self.told_at.set(self.position().unwrap_or_default());
    }

    pub fn tell_place(&self) {
        let Some(at) = self.position() else { return };
        if self.told_at.replace(at) != at {
            self.later(WindowEvent::Moved(at));
        }
    }

    /// Whether the mouse is on this popup at a place on `of`, which it opened from. Gives what lies between the two.
    pub fn lies_at(&self, of: &Self, at: Point) -> Option<Point> {
        let mut by = self.offset.get();
        let mut parent = self.popup_parent()?;
        while parent.id != of.id {
            let o = parent.offset.get();
            by = Point::new(by.x + o.x, by.y + o.y);
            parent = parent.popup_parent()?;
        }
        let (at, size) = (Point::new(at.x - by.x, at.y - by.y), self.size.get());
        let wish = self.wish.borrow();
        let takes = wish.input.as_ref().is_none_or(|all| all.iter().any(|r| r.contains(at)));
        (takes && Rect::new(0.0, 0.0, size.w, size.h).contains(at)).then_some(by)
    }

    /// What shows at a place on this popup once it is gone, and where it is there. As in Qt, nothing for a panel, which
    /// waits for the compositor to tell.
    pub fn behind(&self, at: Point) -> Option<(Rc<Self>, Point)> {
        let (parent, o) = (self.popup_parent()?, self.offset.get());
        let at = Point::new(at.x + o.x, at.y + o.y);
        if !parent.mapped.get() {
            return parent.behind(at);
        }
        if matches!(parent.kind, Kind::Layer(_)) {
            return None;
        }
        let size = parent.outer(parent.size.get());
        Rect::new(0.0, 0.0, size.w, size.h).contains(at).then_some((parent, at))
    }

    fn uncover(&self) {
        let seat = self.platform.upgrade().filter(|_| self.mapped.get()).and_then(|p| p.seat());
        if let Some(seat) = seat.filter(|s| s.pointer.is_over(self) && !s.data.is_dragging()) {
            // Some compositors retain the last cursor until the pointer moves. Restore
            // the arrow while we still have the enter serial and pointer focus.
            seat.pointer.reset_cursor();
            if self.grabs() {
                self.queue(|me| Later::Call(Box::new(move || seat.uncovered(&me))));
            }
        }
    }

    pub fn grabs(&self) -> bool {
        self.grabbed.get()
    }

    /// A grab only goes on from the window's or from another grab.
    fn may_grab(&self) -> bool {
        let Kind::Popup { parent, grab, .. } = &self.kind else { return false };
        grab.get().0 && parent.upgrade().is_some_and(|p| p.grabs() || !matches!(p.kind, Kind::Popup { .. }))
    }

    /// Compositors end the connection over a second grab that didn't open from the first.
    fn disturbs_a_grab(&self, platform: &RunePlatform) -> bool {
        platform.windows().iter().any(|w| w.grabs() && !self.is_in(w))
    }

    fn place(&self) -> Option<Place> {
        let Kind::Popup { parent, anchor, .. } = &self.kind else { return None };
        let parent = parent.upgrade()?;
        Some(Place::new(anchor.get(), parent.origin(), self.floating.get()))
    }

    pub fn hold_awake(&self, on: bool) {
        self.awake.set(if on { self.awake.get() + 1 } else { self.awake.get().saturating_sub(1) });
        self.inhibit();
    }

    /// Keeps the inhibitors that are wanted, and those only.
    pub fn inhibit(&self) {
        let Some(platform) = self.platform.upgrade() else { return };
        let (awake, shortcuts) = (self.awake.get() > 0, !self.shortcuts.is_empty());
        self.with(|live, link| {
            if !awake && let Some(old) = live.awake.take() {
                old.destroy();
            }
            if awake && live.awake.is_none() {
                let manager = platform.desk.idle.get(link, 1);
                live.awake = manager.map(|m| m.create_inhibitor(&live.surface, &link.qh, ()));
            }
            if !shortcuts && let Some(old) = live.shortcuts.take() {
                old.destroy();
                self.has_shortcuts.set(false);
            }
            if shortcuts && live.shortcuts.is_none() {
                let to = platform.desk.shortcuts.get(link, 1).zip(platform.seat());
                live.shortcuts = to.map(|(m, s)| m.inhibit_shortcuts(&live.surface, &s.wl, &link.qh, live.of));
            }
        });
    }

    pub fn has_shortcuts(&self) -> bool {
        self.has_shortcuts.get()
    }

    pub fn set_shortcuts(&self, on: bool) {
        if self.has_shortcuts.replace(on) != on {
            self.shortcuts.all().iter().for_each(|h| h(on));
        }
    }

    pub fn configured(&self, f: impl FnOnce(&mut Ask)) {
        self.with(|live, _| {
            let before = live.ask.serial;
            f(&mut live.ask);
            live.superseded |= before.is_some() && before != live.ask.serial;
            if !live.agreed
                && self.takes_keyboard()
                && let Some(platform) = self.platform.upgrade()
            {
                platform.map_keyboard.set(true);
            }
        });
    }

    pub fn decorated(&self, server_side: bool) {
        let own = !server_side && self.wish.borrow().frames_itself();
        self.set_framed(own);
    }

    /// Has the compositor put a popup or a layer at its new size. Until then the window keeps the old one.
    fn ask_size(&self, old: Size) {
        let size = self.floating.get();
        if old == size {
            return;
        }
        if self.live.borrow().is_none() {
            self.size.set(size);
            self.later(WindowEvent::Resized(size));
            return;
        }
        if let Kind::Layer(spec) = &self.kind {
            let spec = spec.borrow().clone();
            return self.change_layer(&spec, old);
        }
        if matches!(self.kind, Kind::Popup { .. }) {
            self.expect(size);
        }
    }

    fn expect(&self, size: Size) {
        let since = Instant::now();
        self.asked.set((size != self.size.get()).then_some((size, since)));
    }

    fn change_layer(&self, old: &LayerSpec, floating: Size) {
        let Kind::Layer(spec) = &self.kind else { return };
        let (spec, size, now) = (spec.borrow(), self.floating.get(), self.size.get());
        let sent = self.with(|live, link| {
            if let Role::Layer(layer) = &live.role {
                let old = role::LayerState::new(layer, old, floating);
                let new = role::LayerState::new(layer, &spec, size);
                if self.mapped.get() {
                    // A closing panel can reset every edge and disappear before the next commit.
                    let original = live.placement.map_or(old, |(first, _)| first);
                    live.placement = (original != new).then_some((original, new));
                    if live.placement.is_some()
                        && let Some(p) = self.platform.upgrade()
                    {
                        p.state_changed.set(true);
                    }
                } else {
                    let (placement, keyboard) = new.send(layer, Some(old));
                    if keyboard && !live.agreed && self.takes_keyboard() {
                        self.request_keyboard(link);
                    }
                    if placement {
                        self.queue_commit(live);
                    }
                }
            }
        });
        if sent.is_some() {
            let (across, down) = role::spans(spec.anchors);
            self.expect(Size::new(if across { now.w } else { size.w }, if down { now.h } else { size.h }));
        }
    }

    /// Shows windows that waited for their parent and keeps popups at their anchors.
    pub fn settle(&self) {
        if self.waits.get() {
            return self.show();
        }
        if !matches!(self.kind, Kind::Popup { .. }) {
            return;
        }
        if self.with(|live, _| live.begun) == Some(false) {
            // It is an error to move it yet, which wlroots 0.20 ends over.
            return;
        }
        let place = self.place();
        if self.placed.get().is_none() || place.is_none() || self.placed.replace(place) == place {
            return;
        }
        self.with(|live, link| {
            let Role::Popup { popup, .. } = &live.role else { return };
            if popup.version() < 3 {
                return self.missing("moving a popup without xdg_wm_base 3");
            }
            if let Some(to) = place.and_then(|p| p.positioner(link)) {
                popup.reposition(&to, 0);
                to.destroy();
            }
        });
    }

    pub fn density(&self) -> f64 {
        self.density.get()
    }

    fn set_framed(&self, on: bool) {
        if self.framed.replace(on) != on {
            self.apply_limits();
            self.apply_regions();
            self.repaint.set(true);
        }
    }
}

fn why(status: &gpu::CurrentSurfaceTexture) -> &'static str {
    use gpu::CurrentSurfaceTexture as T;
    match status {
        T::Lost => "lost",
        T::Occluded => "occluded",
        T::Validation => "an error",
        _ => "for no reason",
    }
}

/// How long to wait after the GPU had no image, `misses` times before this one. A GPU that never has one would keep the
/// main thread busy for ever otherwise.
fn pause(refresh: Duration, misses: u32) -> Duration {
    (refresh * (1 << misses.min(16))).min(Duration::from_secs(1).max(refresh))
}

#[test]
fn a_gpu_without_images_is_asked_less_and_less() {
    let refresh = Duration::from_millis(10);
    assert_eq!([0, 1, 2, 6, 7, u32::MAX].map(|n| pause(refresh, n).as_millis()), [10, 20, 40, 640, 1000, 1000]);
    assert_eq!(pause(Duration::from_secs(2), 5), Duration::from_secs(2));
}

impl Dispatch<WlCallback, Detached> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        Detached(of): &Detached,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = state.platform.window(of.window) else { return };
        if let Some(spare) = w.spare.borrow_mut().as_mut().filter(|s| s.of == *of) {
            spare.detached = true;
        }
    }
}

impl Dispatch<WlSurface, Mutex<Of>> for State {
    fn event(
        state: &mut Self,
        _: &WlSurface,
        event: wl_surface::Event,
        of: &Mutex<Of>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_surface::Event as E;
        let of = *of.lock().unwrap();
        let Some(w) = state.platform.alive(&of) else { return };
        let id = |o: &rune_wayland::protocol::wl_output::WlOutput| o.data::<u32>().copied().unwrap_or(0);
        match event {
            E::Enter { output } => {
                w.with(|live, _| live.outputs.push(id(&output)));
                w.check_outputs();
            }
            E::Leave { output } => {
                w.with(|live, _| live.outputs.retain(|o| *o != id(&output)));
                w.check_outputs();
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else { return };
        let density = f64::from(scale) / 120.0;
        match state.platform.alive(of) {
            Some(w) => w.set_density(density),
            None => state.platform.each_cover(|c| c.scaled(of, density)),
        }
    }
}

impl Dispatch<WlCallback, Settled> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        Settled(of): &Settled,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = state.platform.alive(of) else { return };
        if w.popup_parent().is_some_and(|p| p.is_over()) {
            return;
        }
        w.with(|live, _| live.begin());
    }
}

impl Dispatch<WlCallback, Of> for State {
    fn event(state: &mut Self, c: &WlCallback, _: wl_callback::Event, of: &Of, _: &Connection, _: &QueueHandle<Self>) {
        if let Some(w) = state.platform.alive(of) {
            w.with(|live, _| live.callbacks.retain(|other| other != c));
            w.shown.set(Some(Instant::now()));
            w.owed.set(w.owed.get().saturating_sub(1));
            if w.owed.get() == 0 {
                w.waiting.set(None);
            }
        }
    }
}

impl Dispatch<WpPresentationFeedback, Of> for State {
    fn event(
        state: &mut Self,
        _: &WpPresentationFeedback,
        event: wp_presentation_feedback::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wp_presentation_feedback::Event as E;
        let Some((w, link)) = state.platform.alive(of).zip(state.platform.link()) else { return };
        let (tv_sec_hi, tv_sec_lo, tv_nsec, refresh) = match event {
            E::Presented { tv_sec_hi, tv_sec_lo, tv_nsec, refresh, .. } => (tv_sec_hi, tv_sec_lo, tv_nsec, refresh),
            E::Discarded => return w.reported(false),
            _ => return,
        };
        w.reported(true);
        let at = Duration::new(u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo), tv_nsec);
        if let Some(at) = link.instant(at) {
            let told = Duration::from_nanos(refresh.into());
            if told.is_zero() {
                state.platform.pace.guess(w.seen.get().map(|s| s.0), at);
            }
            w.seen.set(Some((at, told)));
        }
    }
}
