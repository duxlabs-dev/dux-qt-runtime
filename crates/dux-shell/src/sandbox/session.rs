// Ported from dux-qt-runtime (LGPL-3.0-only).
//! One run of a worker: its windows, as the shell knows of them. Nothing of it reaches the next one.
//!
//! What the user does here counts at once, and the host hears of it afterwards. What the host still tells of a window by
//! then is checked against that.
use super::*;
use dux_quick::scene;
use dux_sandbox::host::{Order, Start, Taken, Wake, Worker};
use dux_sandbox::window::{
    self as wire, Area, Content, GpuBuffer, Key, Layer, Memory, Placement, WindowEvent, WindowOrder,
};
use dux_scene::{ClientBuffers, ClientDmabuf, ClientFrame, ClientMemory, ClientSurface, ClientTold, Rect};
use std::rc::Weak;
use std::sync::Arc;

/// The end of a worker that the shell holds. Tests have one without a worker.
pub(super) trait Hub {
    fn order(&self, order: Order);
    fn take(&self) -> Taken;
}
impl Hub for Worker {
    fn order(&self, order: Order) {
        Self::order(self, order)
    }
    fn take(&self) -> Taken {
        Self::take(self)
    }
}
type Starts = dyn Fn(Start, Wake) -> Result<Rc<dyn Hub>, String>;
/// What starts workers.
pub(super) struct Starter(pub Box<Starts>);
impl Default for Starter {
    fn default() -> Self {
        Self(Box::new(|start, wake| Ok(Rc::new(Worker::start(start, wake)?))))
    }
}

pub(super) struct Session {
    pub id: u64,
    pub owner: WeakObj,
    hub: RefCell<Option<Rc<dyn Hub>>>,
    /// Draws the worker's pictures. `None` where nothing can.
    pub renderer: Option<Rc<dyn ClientBuffers>>,
    pub hidden: Cell<bool>,
    /// It may have windows of its own on the screens.
    pub may_have_layers: bool,
    pub mark: Option<WeakObj>,
    pub marks: RefCell<Vec<WeakObj>>,
    /// In the order they were made.
    windows: RefCell<Vec<Rc<Window>>>,
    surfaces: RefCell<Vec<Rc<Surface>>>,
    buffers: RefCell<Vec<Arc<Shared>>>,
    pub input: input::Queue,
    /// Calls that wait for an answer.
    pub requests: RefCell<Vec<(u64, WeakObj)>>,
    pub programs: RefCell<Vec<Program>>,
    /// Of the rules for its IPC targets.
    pub policy: Cell<u64>,
    /// A later turn sends it the context.
    pub context_waits: Cell<bool>,
}

/// One that runs for the worker, by the call that asked for it.
pub(super) struct Program {
    pub call: u64,
    /// The worker has let it go, and the shell hasn't.
    pub is_tracked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Shown by its title inside of the shell, or among the user's own windows.
    Toplevel,
    Layer,
    /// On the window with this key.
    Popup(Key),
}

pub(super) struct Window {
    pub key: Key,
    pub kind: Kind,
    pub surface: Rc<Surface>,
    pub title: RefCell<Rc<str>>,
    /// It is among the user's own windows.
    pub floating: Cell<bool>,
    pub mapped: Cell<bool>,
    pub minimum: Cell<(i32, i32)>,
    pub maximum: Cell<(i32, i32)>,
    pub layer: RefCell<Option<Layer>>,
    /// Its top may be above the screen.
    pub at_bottom: Cell<bool>,
    pub placement: Cell<Placement>,
    /// The shell has closed it, or won't show it.
    pub dismissed: Cell<bool>,
    /// It counts among those that are on the screens, also while the shell's window for it is being made.
    pub hosted: Cell<bool>,
    /// The shell's own window that shows it.
    pub host: RefCell<WeakObj>,
    /// The item that gives it its size, and the last that gave it input.
    sized_by: RefCell<WeakObj>,
    /// `None` until it was answered at all, which its worker waits for before it draws.
    requested: Cell<Option<Option<(i32, i32)>>>,
    pub last_used: RefCell<WeakObj>,
}

pub(super) struct Surface {
    pub key: Key,
    picture: RefCell<Option<Rc<dyn ClientSurface>>>,
    pub shown: Cell<Shown>,
    /// `None` if all of it takes input.
    pub input: RefCell<Option<Arc<[Area]>>>,
    /// The first and the last commit whose picture the worker waits to hear was seen.
    waits: Cell<Option<(u64, u64)>>,
    /// The items that show it.
    pub viewers: RefCell<Vec<WeakObj>>,
    /// The scale and the screen that the worker was told.
    pub place: RefCell<Option<(f64, Option<String>)>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shown {
    pub has_picture: bool,
    pub size: (i32, i32),
    pub buffer: (u32, u32),
    pub source: [f64; 4],
}

impl Surface {
    pub fn viewers(&self) -> Vec<Obj> {
        self.viewers.borrow().iter().filter_map(WeakObj::upgrade).collect()
    }
    fn clear(&self) {
        self.shown.take();
        let picture = self.picture.borrow().clone();
        if let Some(picture) = picture {
            picture.show(None)
        }
    }
    pub fn texture(&self) -> Option<u64> {
        self.picture.borrow().as_ref().map(|p| p.texture())
    }
}

impl Window {
    fn new(key: Key, kind: Kind, surface: Rc<Surface>) -> Rc<Self> {
        Rc::new(Self {
            key,
            kind,
            surface,
            title: RefCell::new("".into()),
            floating: Cell::default(),
            mapped: Cell::default(),
            minimum: Cell::default(),
            maximum: Cell::default(),
            layer: RefCell::default(),
            at_bottom: Cell::default(),
            placement: Cell::default(),
            dismissed: Cell::default(),
            hosted: Cell::default(),
            host: RefCell::default(),
            sized_by: RefCell::default(),
            requested: Cell::default(),
            last_used: RefCell::default(),
        })
    }
    pub fn host(&self) -> Option<Obj> {
        there(&self.host.borrow())
    }
}

/// A worker's buffer, for the renderer. It imports the same one only once.
struct Shared(Arc<GpuBuffer>);
impl ClientDmabuf for Shared {
    fn modifier(&self) -> u64 {
        self.0.modifier
    }
    fn planes(&self) -> Vec<(std::os::fd::BorrowedFd<'_>, u32, u32)> {
        use std::os::fd::AsFd;
        self.0.planes.iter().map(|p| (p.file.as_fd(), p.offset, p.stride)).collect()
    }
}

impl Session {
    pub fn new(o: &Obj, id: u64, hub: Rc<dyn Hub>, may_have_layers: bool, mark: Option<Obj>) -> Rc<Self> {
        Rc::new(Self {
            id,
            owner: o.downgrade(),
            hub: RefCell::new(Some(hub)),
            renderer: config(o).platform.as_ref().and_then(|p| p.client_buffers()),
            hidden: Cell::new(o.flag(types::sandbox::HIDDEN)),
            may_have_layers,
            mark: mark.map(|m| m.downgrade()),
            marks: RefCell::default(),
            windows: RefCell::default(),
            surfaces: RefCell::default(),
            buffers: RefCell::default(),
            input: input::Queue::default(),
            requests: RefCell::default(),
            programs: RefCell::default(),
            policy: Cell::default(),
            context_waits: Cell::default(),
        })
    }
    /// The `Sandbox`, for as long as this is what it runs.
    pub fn owner(&self) -> Option<Obj> {
        self.owner.upgrade().filter(|_| !self.has_ended())
    }
    pub fn has_ended(&self) -> bool {
        self.hub.borrow().is_none()
    }
    pub fn order(&self, order: Order) {
        let hub = self.hub.borrow().clone();
        if let Some(hub) = hub {
            hub.order(order)
        }
    }
    pub fn order_window(&self, order: WindowOrder) {
        self.order(Order::Window(order))
    }
    pub fn take(&self) -> Taken {
        // It is done with the buffers that only the renderer's side still knows.
        self.buffers.borrow_mut().retain(|b| Arc::strong_count(&b.0) > 1);
        let hub = self.hub.borrow().clone();
        hub.map(|hub| hub.take()).unwrap_or_default()
    }
    pub fn windows(&self) -> Vec<Rc<Window>> {
        self.windows.borrow().clone()
    }
    pub fn window(&self, key: Key) -> Option<Rc<Window>> {
        self.windows.borrow().iter().find(|w| w.key == key).cloned()
    }
    fn surface(&self, key: Key) -> Option<Rc<Surface>> {
        self.surfaces.borrow().iter().find(|s| s.key == key).cloned()
    }
    /// The one that an item with this name shows.
    pub fn named(&self, name: &str) -> Option<Rc<Window>> {
        let is = |w: &&Rc<Window>| w.kind == Kind::Toplevel && !w.floating.get() && **w.title.borrow() == *name;
        self.windows.borrow().iter().find(is).cloned()
    }
    pub fn popups(&self, of: Key) -> Vec<Rc<Window>> {
        self.windows.borrow().iter().filter(|w| w.kind == Kind::Popup(of)).cloned().collect()
    }

    /// Nothing of the worker is there when this returns, other than the shell's windows for it, which go in the next turn:
    /// one of them may be what has just been clicked.
    pub fn end(&self, o: &Obj) {
        let hub = self.hub.take();
        self.input.end(o.engine());
        for w in self.windows.take() {
            let host = w.host();
            w.surface.viewers().iter().for_each(|v| surface::bind(v, None));
            if let Some(host) = host {
                host.destroy_later()
            }
        }
        self.surfaces.take();
        self.buffers.take();
        drop(hub);
    }

    /// Something a worker did with its windows.
    pub fn happened(self: &Rc<Self>, o: &Obj, event: WindowEvent) {
        match event {
            WindowEvent::Toplevel { window, surface, title, minimum, maximum } => {
                if let Some(w) = self.add(window, Kind::Toplevel, surface) {
                    w.title.replace(title.into());
                    w.minimum.set(minimum);
                    w.maximum.set(maximum);
                    self.rebind(o);
                    if w.requested.get().is_none() {
                        self.request(&w, None)
                    }
                }
            }
            WindowEvent::Title { window, title } => {
                let Some(w) = self.window(window) else { return };
                let title: Rc<str> = title.into();
                w.title.replace(title.clone());
                if let Some(host) = w.host() {
                    host.set(crate::window::floating::TITLE, title)
                }
                self.rebind(o);
            }
            WindowEvent::Floating { window } => {
                if let Some(w) = self.window(window) {
                    w.floating.set(true);
                    self.rebind(o);
                }
            }
            WindowEvent::SizeBounds { window, minimum, maximum } => {
                if let Some(w) = self.window(window) {
                    w.minimum.set(minimum);
                    w.maximum.set(maximum);
                    layers::bound(self, &w);
                }
            }
            WindowEvent::Layer { window, surface, layer } => {
                if let Some(w) = self.add(window, Kind::Layer, surface) {
                    w.layer.replace(Some(layer));
                    layers::open(self, o, &w);
                }
            }
            WindowEvent::LayerChanged { window, layer } => {
                if let Some(w) = self.window(window).filter(|w| w.kind == Kind::Layer) {
                    w.layer.replace(Some(layer));
                    layers::refresh(self);
                }
            }
            WindowEvent::Popup { window, surface, parent, placement } => {
                let on_window = self.window(parent).is_some_and(|p| !matches!(p.kind, Kind::Popup(_)));
                let Some(w) = self.add(window, Kind::Popup(parent), surface) else { return };
                w.placement.set(placement);
                if on_window {
                    popups::added(self, &w);
                } else {
                    self.dismiss(&w);
                }
            }
            WindowEvent::PopupMoved { window, placement } => {
                if let Some(w) = self.window(window) {
                    w.placement.set(placement);
                    popups::place(&w);
                }
            }
            WindowEvent::PopupGrab { window, press } => {
                if let Some(w) = self.window(window) {
                    popups::grab(self, &w, press);
                }
            }
            WindowEvent::Mapped { window, mapped } => {
                let Some(w) = self.window(window).filter(|w| !mapped || !w.dismissed.get()) else { return };
                w.mapped.set(mapped);
                match w.kind {
                    Kind::Toplevel => layers::floating_mapped(self, o, &w),
                    Kind::Layer if !mapped => layers::drop(self, &w),
                    _ => {}
                }
                changed(&w.surface);
            }
            WindowEvent::Gone { window } => {
                let Some(w) = self.window(window) else { return };
                self.windows.borrow_mut().retain(|w| w.key != window);
                w.mapped.set(false);
                match w.kind {
                    Kind::Popup(_) => popups::gone(&w),
                    _ => layers::drop(self, &w),
                }
                for viewer in w.surface.viewers() {
                    surface::unbind(&viewer, &w);
                }
                // The worker only then has the buffer back.
                w.surface.clear();
                for popup in self.popups(window) {
                    self.dismiss(&popup);
                }
                self.rebind(o);
            }
            WindowEvent::SurfaceGone { surface } => self.surfaces.borrow_mut().retain(|s| s.key != surface),
            WindowEvent::Cursor { surface, shape } => {
                if let Some(s) = self.surface(surface) {
                    s.viewers().iter().for_each(|v| surface::set_cursor(v, shape));
                }
            }
            WindowEvent::Content { surface, content } => {
                if let Some(s) = self.surface(surface) {
                    self.show(o, &s, content);
                }
            }
        }
    }

    /// `None` if there is one with this key.
    fn add(&self, key: Key, kind: Kind, surface: Key) -> Option<Rc<Window>> {
        if self.window(key).is_some() {
            return None;
        }
        let surface = self.surface(surface).unwrap_or_else(|| {
            let new = Rc::new(Surface {
                key: surface,
                picture: RefCell::default(),
                shown: Cell::default(),
                input: RefCell::default(),
                waits: Cell::default(),
                viewers: RefCell::default(),
                place: RefCell::default(),
            });
            self.surfaces.borrow_mut().push(new.clone());
            new
        });
        let window = Window::new(key, kind, surface);
        self.windows.borrow_mut().push(window.clone());
        Some(window)
    }

    /// Other windows have the names that the items look for.
    fn rebind(&self, o: &Obj) {
        for viewer in system::viewers(o) {
            if self.has_ended() {
                return;
            }
            surface::rebind(&viewer);
        }
    }

    fn show(self: &Rc<Self>, o: &Obj, s: &Rc<Surface>, content: Content) {
        let has_picture = content.frame.is_some();
        let is_new = s.picture.borrow().is_none() && has_picture;
        if is_new {
            let Some(renderer) = &self.renderer else {
                return self.order(Order::Refused { reason: "only a Wayland session can show them".into() });
            };
            let (session, surface) = (Rc::downgrade(self), Rc::downgrade(s));
            s.picture.replace(Some(renderer.surface(Rc::new(move |told| {
                if let (Some(session), Some(surface)) = (session.upgrade(), surface.upgrade()) {
                    session.told(&surface, told)
                }
            }))));
        }
        let buffer = content.frame.as_ref().map_or_else(|| s.shown.get().buffer, |f| f.size);
        if content.wants_presented {
            let first = s.waits.get().map_or(content.commit, |(first, _)| first);
            s.waits.set(Some((first, content.commit)));
        }
        let frame = content.frame.map(|frame| ClientFrame {
            commit: content.commit,
            serial: frame.serial,
            size: frame.size,
            format: frame.format,
            memory: self.memory(frame.memory),
        });
        let picture = s.picture.borrow().clone();
        if let Some(picture) = picture {
            picture.show(frame)
        }
        let is_finite = content.source.iter().all(|n| n.is_finite());
        let source = if is_finite { content.source } else { [0., 0., f64::from(buffer.0), f64::from(buffer.1)] };
        let before = s.shown.replace(Shown { has_picture, size: content.size, buffer, source });
        let input = s.input.replace(content.input);
        if input != *s.input.borrow() {
            layers::take_region(self, s);
            // The mouse may be over what takes input now, or no longer does.
            s.viewers().iter().filter_map(scene::of).for_each(|scene| scene.look_again());
        }
        if before != s.shown.get() && !o.is_ending() {
            changed(s)
        }
    }

    fn memory(&self, memory: Memory) -> ClientMemory {
        match memory {
            Memory::Pixels { bytes, damage } => {
                let rect = |a: &Area| Rect { x: a.x.into(), y: a.y.into(), w: a.width.into(), h: a.height.into() };
                ClientMemory::Pixels { bytes, damage: damage.map(|d| d.iter().map(rect).collect()) }
            }
            Memory::Gpu(frame) => {
                let mut buffers = self.buffers.borrow_mut();
                let known = buffers.iter().find(|b| Arc::ptr_eq(&b.0, &frame.buffer)).cloned();
                let buffer = known.unwrap_or_else(|| {
                    let new = Arc::new(Shared(frame.buffer.clone()));
                    buffers.push(new.clone());
                    new
                });
                ClientMemory::Gpu { buffer, lease: Box::new(frame) }
            }
        }
    }

    fn told(&self, s: &Surface, told: ClientTold) {
        match told {
            ClientTold::Presented(commit) => {
                if let Some((_, last)) = s.waits.get().filter(|(first, _)| *first <= commit) {
                    // Of those in between only the last is known. Nobody minds to hear of one more.
                    s.waits.set((commit < last).then(|| (commit + 1, last)));
                    self.order(Order::Presented { surface: s.key, commit });
                }
            }
            ClientTold::Refused(why) => {
                let Some(o) = self.owner() else { return };
                log(o.engine(), &SHELL, Level::Warning, &format!("Could not show what a worker drew: {why}"));
                self.order(Order::Refused { reason: "the renderer refused a buffer".into() });
            }
        }
    }

    /// The worker hears that it is closed. Nothing of it shows from now on.
    pub fn dismiss(&self, w: &Window) {
        if w.dismissed.replace(true) {
            return;
        }
        self.order_window(WindowOrder::Close { window: w.key });
        if w.mapped.replace(false) {
            changed(&w.surface)
        }
    }

    pub fn set_hidden(self: &Rc<Self>, hidden: bool) {
        if self.hidden.replace(hidden) == hidden {
            return;
        }
        self.order(Order::WindowsHidden(hidden));
        let windows = self.windows();
        if hidden {
            // Shown or not: one that waits for its first picture would come up later.
            for w in windows.iter().filter(|w| matches!(w.kind, Kind::Popup(_))) {
                self.dismiss(w);
            }
        }
        layers::refresh(self);
        for w in windows.iter().filter(|w| w.kind == Kind::Layer) {
            w.surface.viewers().iter().for_each(surface::showing_changed);
        }
    }

    /// The size an item wants a window to have. It is the one that decides until it lets go.
    pub fn set_size(&self, w: &Window, by: &Obj, size: (i32, i32)) {
        w.sized_by.replace(by.downgrade());
        self.request(w, Some(size));
    }
    /// Whether an item that is still there has given the window a size.
    pub fn has_size(&self, w: &Window) -> bool {
        w.requested.get().flatten().is_some() && w.sized_by.borrow().upgrade().is_some()
    }
    /// The item is out of sight, so one that isn't decides, or the worker if that shows the window as it is.
    pub fn pass_size_on(&self, w: &Window, by: &Obj) {
        if !w.sized_by.borrow().is(by) {
            return;
        }
        if let Some(other) = w.surface.viewers().iter().find(|v| *v != by && surface::fills(v)) {
            surface::ask_for_size(other)
        } else if surface::is_seen_besides(w, by) {
            self.release_size(w, by)
        }
    }
    /// Another item shows the window now.
    pub fn take_size_from_hidden(&self, w: &Window) {
        let by = w.sized_by.borrow().upgrade().filter(|by| !surface::fills(by));
        if let Some(by) = by {
            self.pass_size_on(w, &by)
        }
    }
    pub fn release_size(&self, w: &Window, by: &Obj) {
        if !w.sized_by.borrow().is(by) {
            return;
        }
        w.sized_by.take();
        w.surface.viewers().iter().filter(|v| *v != by).for_each(surface::ask_for_size);
        if w.sized_by.borrow().upgrade().is_none() {
            self.request(w, None)
        }
    }
    fn request(&self, w: &Window, size: Option<(i32, i32)>) {
        let size = size.filter(|(width, height)| *width > 0 && *height > 0);
        if w.requested.replace(Some(size)) != Some(size) {
            self.order_window(WindowOrder::Resize { window: w.key, size });
        }
    }
}

/// A window of this surface came or went, or has another size.
fn changed(s: &Surface) {
    s.viewers().iter().for_each(surface::content_changed);
}

/// The size of the screen with this name. Without one, of the smallest there is: a compositor picks any.
pub(super) fn screen_size(o: &Obj, name: Option<&str>) -> (i32, i32) {
    let largest = dux_sandbox::server::limits::BUFFER_AXIS;
    let screens = config(o).platform.as_ref().map(|p| p.screens()).unwrap_or_default();
    let size = |s: &dux_scene::Screen| (s.geometry.w.round() as i32, s.geometry.h.round() as i32);
    if let Some(screen) = name.and_then(|name| screens.iter().find(|s| s.name == name)) {
        return size(screen);
    }
    screens.iter().map(size).fold((largest, largest), |a, b| (a.0.min(b.0), a.1.min(b.1)))
}

pub(super) fn screens(o: &Obj) -> Vec<wire::Screen> {
    let screens = config(o).platform.as_ref().map(|p| p.screens()).unwrap_or_default();
    let whole = |n: f64| n.round() as i32;
    let screen = |s: dux_scene::Screen| wire::Screen {
        name: s.name,
        position: (whole(s.geometry.x), whole(s.geometry.y)),
        size: (whole(s.geometry.w), whole(s.geometry.h)),
        scale: s.scale,
        refresh: whole(s.refresh_hz * 1000.),
    };
    screens.into_iter().map(screen).collect()
}
pub(super) fn screen_name(o: &Obj, id: Option<u64>) -> Option<String> {
    let id = id?;
    config(o).platform.as_ref()?.screens().into_iter().find(|s| s.id == id).map(|s| s.name)
}
pub(super) type WeakSession = Weak<Session>;
