//! `Window`: a scene in a window of the desktop.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use dux_engine::{Ends, Engine, Error, Native, Obj, ObjList, Slot, Value, WeakObj, class};
use dux_scene::{
    AccessTree, Frame, InputEvent, Point, PopupAnchor, Rect, Size, WindowEvent, WindowHandler, WindowRole, WindowSpec,
    WindowState,
};

use crate::item::{self, is_item};
use crate::scene::{self, Client, Scene, SceneChange, WeakScene};
use crate::{app, host, screens};

type R = Result<Value, Error>;

const HIDDEN: u32 = 0;
const AUTOMATIC: u32 = 1;
const WINDOWED: u32 = 2;
const MINIMIZED: u32 = 3;
const MAXIMIZED: u32 = 4;
const FULL_SCREEN: u32 = 5;

// `Qt.WindowFlags`.
const TYPE_MASK: u32 = 0xff;
const POPUP: u32 = 9;
const TOOL_TIP: u32 = 13;
pub(crate) const FRAMELESS: u32 = 0x0800;

pub(crate) const LARGEST: f64 = 16_777_215.0;

class! {
    pub WINDOW "Window": dux_engine::builtin::QT_OBJECT, mod window {
        state: |o| Rc::new(State::new(o.engine()));
        default: "data";
        attached: ATTACHED;
        props {
            TITLE "title": Ty::String;
            MODALITY "modality": Ty::Enum("WindowModality");
            FLAGS "flags": Ty::Enum("WindowType") => Def::Num(1.0);
            X "x": Ty::Int, flag::VALUED;
            Y "y": Ty::Int, flag::VALUED;
            WIDTH "width": Ty::Int, flag::VALUED;
            HEIGHT "height": Ty::Int, flag::VALUED;
            MINIMUM_WIDTH "minimumWidth": Ty::Int;
            MINIMUM_HEIGHT "minimumHeight": Ty::Int;
            MAXIMUM_WIDTH "maximumWidth": Ty::Int => Def::Num(LARGEST);
            MAXIMUM_HEIGHT "maximumHeight": Ty::Int => Def::Num(LARGEST);
            VISIBLE "visible": Ty::Bool, flag::VALUED | flag::VIRTUAL;
            ACTIVE "active": Ty::Bool, flag::READONLY | flag::COMPUTED;
            VISIBILITY "visibility": Ty::Enum("Visibility"), flag::VALUED | flag::VIRTUAL;
            CONTENT_ORIENTATION "contentOrientation": Ty::Enum("ScreenOrientation");
            OPACITY "opacity": Ty::Real => Def::Num(1.0);
            TRANSIENT_PARENT "transientParent": Ty::Object("Window");
            DATA "data": Ty::List(""), flag::COMPUTED;
            COLOR "color": Ty::Color => Def::Color(1.0, 1.0, 1.0, 1.0);
            CONTENT_ITEM "contentItem": Ty::Object("Item"), flag::READONLY | flag::CONSTANT | flag::VIRTUAL;
            ACTIVE_FOCUS_ITEM "activeFocusItem": Ty::Object("Item"), flag::READONLY | flag::COMPUTED;
            PALETTE "palette": Ty::Group(&crate::palette::PALETTE), flag::RESET | flag::VIRTUAL;
            DEVICE_PIXEL_RATIO "devicePixelRatio": Ty::Real, flag::READONLY | flag::COMPUTED;
            SCREEN "screen": Ty::Object("");
        }
        signals {
            CLOSING "closing"("close");
            FRAME_SWAPPED "frameSwapped";
            SCENE_GRAPH_INITIALIZED "sceneGraphInitialized";
            SCENE_GRAPH_INVALIDATED "sceneGraphInvalidated";
            SCENE_GRAPH_ABOUT_TO_STOP "sceneGraphAboutToStop";
            BEFORE_SYNCHRONIZING "beforeSynchronizing";
            AFTER_SYNCHRONIZING "afterSynchronizing";
            BEFORE_RENDERING "beforeRendering";
            AFTER_RENDERING "afterRendering";
            AFTER_ANIMATING "afterAnimating";
            SCENE_GRAPH_ERROR "sceneGraphError"("error", "message");
        }
        methods {
            "requestActivate()" => |o, _| { native(o, |w| w.activate()); Ok(Value::Undefined) };
            "raise()" => |o, _| { native(o, |w| w.activate()); Ok(Value::Undefined) };
            // No desktop lets a window go below others on its own wish.
            "lower()" => |_, _| Ok(Value::Undefined);
            "alert(int)" => |_, _| Ok(Value::Undefined);
            "setVisible(bool)" => |o, a| write(o, window::VISIBLE, a);
            "show()" => |o, _| show(o, WINDOWED);
            "hide()" => |o, _| show(o, HIDDEN);
            "showMinimized()" => |o, _| show(o, MINIMIZED);
            "showMaximized()" => |o, _| show(o, MAXIMIZED);
            "showFullScreen()" => |o, _| show(o, FULL_SCREEN);
            "showNormal()" => |o, _| show(o, WINDOWED);
            "close()" => |o, _| Ok(Value::Bool(close(o)));
            "startSystemMove()" => |o, _| Ok(Value::Bool(native(o, |w| w.start_move())));
            "startSystemResize(Qt::Edges)" => |o, a| {
                let edges = a.first().map_or(0.0, Value::number) as u32;
                Ok(Value::Bool(native(o, |w| w.start_resize(edges))))
            };
            "setTitle(QString)" => |o, a| write(o, window::TITLE, a);
            "setX(int)" => |o, a| write(o, window::X, a);
            "setY(int)" => |o, a| write(o, window::Y, a);
            "setWidth(int)" => |o, a| write(o, window::WIDTH, a);
            "setHeight(int)" => |o, a| write(o, window::HEIGHT, a);
            "setMinimumWidth(int)" => |o, a| write(o, window::MINIMUM_WIDTH, a);
            "setMinimumHeight(int)" => |o, a| write(o, window::MINIMUM_HEIGHT, a);
            "setMaximumWidth(int)" => |o, a| write(o, window::MAXIMUM_WIDTH, a);
            "setMaximumHeight(int)" => |o, a| write(o, window::MAXIMUM_HEIGHT, a);
            "setGeometry(QRect)(int,int,int,int)" => set_geometry;
            "requestUpdate()" => |o, _| { redraw(o); Ok(Value::Undefined) };
            "update()" => |o, _| { redraw(o); Ok(Value::Undefined) };
            "releaseResources()" => |_, _| Ok(Value::Undefined);
        }
        enums {
            "Visibility" {
                Hidden = 0, AutomaticVisibility = 1, Windowed = 2, Minimized = 3, Maximized = 4, FullScreen = 5
            }
        }
    }
}

class! {
    pub ATTACHED "QQuickWindowAttached": dux_engine::builtin::QT_OBJECT, mod attached {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Attached::default());
        props {
            VISIBILITY "visibility": Ty::Enum("Visibility"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            ACTIVE "active": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ACTIVE_FOCUS_ITEM "activeFocusItem": Ty::Object("Item"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            CONTENT_ITEM "contentItem": Ty::Object("Item"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            WIDTH "width": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HEIGHT "height": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            WINDOW "window": Ty::Object(""), flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
    }
}

class! {
    pub CLOSE_EVENT "CloseEvent": dux_engine::builtin::QT_OBJECT, mod close_event {
        kind: Kind::Abstract("");
        props { ACCEPTED "accepted": Ty::Bool => Def::Bool(true); }
    }
}

/// The desktop's side of a window.
#[derive(Default)]
struct Surface(RefCell<Option<Rc<dyn dux_scene::Window>>>);

impl Client for Surface {
    fn window(&self) -> Option<Rc<dyn dux_scene::Window>> {
        self.0.borrow().clone()
    }
}

struct State {
    scene: Scene,
    surface: Rc<Surface>,
    /// What isn't an item among the window's `data`.
    resources: RefCell<Vec<Obj>>,
    /// Asked for before the object was complete, or while its transient parent is hidden.
    wanted: Cell<Option<u32>>,
    /// The size those who listen know. The properties run ahead of it until the desktop resized the window.
    told: Cell<(f64, f64)>,
    /// The same for the position.
    told_at: Cell<Point>,
    /// Someone chose the position, rather than the desktop.
    placed: Cell<bool>,
    parent_set: Cell<bool>,
    parent_watch: RefCell<(WeakScene, u64)>,
    /// The scene writes a property, not code.
    following: Cell<bool>,
    /// Listens for what the title depends on.
    titled: Cell<u64>,
}

impl State {
    fn new(e: &Engine) -> Self {
        let surface = Rc::new(Surface::default());
        let scene = Scene::new(e);
        scene.set_client(surface.clone());
        Self {
            scene,
            surface,
            resources: RefCell::default(),
            wanted: Cell::default(),
            told: Cell::default(),
            told_at: Cell::default(),
            placed: Cell::default(),
            parent_set: Cell::default(),
            parent_watch: RefCell::default(),
            following: Cell::default(),
            titled: Cell::default(),
        }
    }
}

fn state(o: &Obj) -> &State {
    o.state().expect("only windows are asked for their window state")
}

/// The scene a `Window` shows.
pub fn scene_of(o: &Obj) -> Option<Scene> {
    o.state::<State>().map(|s| s.scene.clone())
}

fn native(o: &Obj, f: impl FnOnce(&dyn dux_scene::Window)) -> bool {
    let w = state(o).surface.window();
    w.inspect(|w| f(&**w)).is_some()
}

fn title(o: &Obj) -> String {
    dux_engine::qt_api::window_title(o.engine(), &o.string(window::TITLE))
}

fn write(o: &Obj, slot: Slot, a: &[Value]) -> R {
    o.write(slot, a.first().cloned().unwrap_or_default())?;
    Ok(Value::Undefined)
}

fn set_geometry(o: &Obj, a: &[Value]) -> R {
    let r = match a {
        [Value::Rect(r)] => **r,
        [x, y, w, h] => Rect::new(x.number(), y.number(), w.number(), h.number()),
        _ => return Err(Error::new("Insufficient arguments")),
    };
    for (slot, n) in [(window::X, r.x), (window::Y, r.y), (window::WIDTH, r.w), (window::HEIGHT, r.h)] {
        o.set(slot, n);
    }
    Ok(Value::Undefined)
}

fn redraw(o: &Obj) {
    state(o).scene.mark();
}

fn show(o: &Obj, how: u32) -> R {
    set_visibility(o, how);
    Ok(Value::Undefined)
}

pub(crate) fn is_shown(o: &Obj) -> bool {
    !o.is_destroyed() && state(o).scene.is_visible()
}

fn is_popup(flags: u32) -> bool {
    matches!(flags & TYPE_MASK, POPUP | TOOL_TIP)
}

/// Whether the application isn't there for this one: it belongs to another window, or is only a popup.
pub(crate) fn is_secondary(o: &Obj) -> bool {
    o.obj(window::TRANSIENT_PARENT).is_some() || is_popup(o.num(window::FLAGS) as u32)
}

/// Asks its handlers, and hides the window if they let it go.
pub fn close(o: &Obj) -> bool {
    if !state(o).scene.is_visible() {
        return true;
    }
    let e = Obj::of(o.engine(), &CLOSE_EVENT);
    o.emit(window::CLOSING, &[Value::Object(e.clone())]);
    let agreed = e.flag(close_event::ACCEPTED);
    if agreed && !o.is_destroyed() {
        set_visibility(o, HIDDEN);
        if let Some(host) = o.engine().provided::<host::Host>().filter(|_| !is_secondary(o)) {
            host.closed();
        }
    }
    agreed
}

fn set_visibility(o: &Obj, how: u32) {
    let s = state(o);
    let how = if how == AUTOMATIC { WINDOWED } else { how };
    let waits = how != HIDDEN && o.obj(window::TRANSIENT_PARENT).is_some_and(|p| !state(&p).scene.is_visible());
    s.wanted.set(waits.then_some(how));
    let old = s.scene.visibility();
    if waits || old == how {
        return;
    }
    s.following.set(true);
    if how == HIDDEN {
        s.scene.set_inactive();
    }
    o.set_quiet(window::VISIBILITY, f64::from(how));
    o.set(window::VISIBLE, how != HIDDEN);
    s.following.set(false);
    if o.is_destroyed() || o.num(window::VISIBILITY) as u32 != how {
        return;
    }
    o.announce(window::VISIBILITY);
    if o.is_destroyed() || o.num(window::VISIBILITY) as u32 != how {
        return;
    }
    s.scene.set_visibility(how);
    if how == HIDDEN {
        native(o, |w| w.hide());
        return;
    }
    present(o, how, old);
    if s.scene.is_visible() {
        s.scene.shown();
    }
}

fn present(o: &Obj, how: u32, old: u32) {
    let s = state(o);
    if old != HIDDEN {
        native(o, |w| w.set_state(state_for(how)));
        return;
    }
    if s.surface.window().is_none() && !open(o) {
        return;
    }
    native(o, |w| {
        w.set_state(state_for(how));
        w.show();
        w.request_frame();
    });
}

fn state_for(how: u32) -> WindowState {
    match how {
        MINIMIZED => WindowState::Minimized,
        MAXIMIZED => WindowState::Maximized,
        FULL_SCREEN => WindowState::Fullscreen,
        _ => WindowState::Normal,
    }
}

fn open(o: &Obj) -> bool {
    let s = state(o);
    let Some(platform) = host::platform(o.engine()) else { return false };
    let size = |w, h| Size::new(o.num(w), o.num(h));
    let limit = |slot| Some(o.num(slot)).filter(|n| *n < LARGEST).unwrap_or(f64::INFINITY);
    let flags = o.num(window::FLAGS) as u32;
    let spec = WindowSpec {
        role: role(o, flags),
        title: title(o),
        app_id: String::new(),
        size: size(window::WIDTH, window::HEIGHT),
        min: size(window::MINIMUM_WIDTH, window::MINIMUM_HEIGHT),
        max: Size::new(limit(window::MAXIMUM_WIDTH), limit(window::MAXIMUM_HEIGHT)),
        screen: o.obj(window::SCREEN).and_then(|s| screens::id_of(&s)),
        flags,
        transparent: o.get(window::COLOR).as_color().is_some_and(|c| c.a < 1.0),
        decorations: flags & FRAMELESS == 0,
        own_frame: true,
        state: state_for(o.num(window::VISIBILITY) as u32),
    };
    s.told.set((spec.size.w, spec.size.h));
    match platform.open(spec, Rc::new(Handler(o.downgrade()))) {
        Ok(w) => {
            s.scene.set_scale(w.scale());
            if s.told.get() == (0.0, 0.0) {
                o.set_quiet(window::WIDTH, w.size().w);
                o.set_quiet(window::HEIGHT, w.size().h);
            }
            *s.surface.0.borrow_mut() = Some(w);
            if s.placed.get() {
                place(o);
            } else if let Some(at) = s.surface.window().and_then(|w| w.position()) {
                o.set_quiet(window::X, at.x);
                o.set_quiet(window::Y, at.y);
            }
            if let Some(host) = o.engine().provided::<host::Host>() {
                host.opened(o);
            }
            true
        }
        Err(e) => {
            o.warn(&format!("The window can't be shown: {e}"));
            false
        }
    }
}

fn role(o: &Obj, flags: u32) -> WindowRole {
    let above = o.obj(window::TRANSIENT_PARENT);
    let parent = above.as_ref().and_then(|p| state(p).surface.window());
    match (above, parent) {
        (Some(above), Some(parent)) if is_popup(flags) => {
            WindowRole::Popup { parent, anchor: anchor(o, &above), grab: flags & TYPE_MASK == POPUP, press: None }
        }
        (_, parent) => WindowRole::Toplevel { parent },
    }
}

/// Where a popup is, from the window it belongs to.
fn anchor(o: &Obj, above: &Obj) -> PopupAnchor {
    let at = Rect::new(o.num(window::X) - above.num(window::X), o.num(window::Y) - above.num(window::Y), 1.0, 1.0);
    // From the top left corner of the point, down and to the right.
    PopupAnchor { rect: at, edges: 1 | 2, gravity: 4 | 8, adjustment: 0 }
}

fn place(o: &Obj) {
    let popup = is_popup(o.num(window::FLAGS) as u32);
    match o.obj(window::TRANSIENT_PARENT).filter(|_| popup) {
        Some(above) => native(o, |w| w.reposition_popup(anchor(o, &above), w.size())),
        None => native(o, |w| w.set_position(position(o))),
    };
}

fn position(o: &Obj) -> Point {
    Point::new(o.num(window::X), o.num(window::Y))
}

struct Handler(WeakObj);

impl WindowHandler for Handler {
    fn frame(&self, now: Instant) -> Option<Frame> {
        let o = self.0.upgrade()?;
        let scene = state(&o).scene.clone();
        scene.advance(now);
        o.emit(window::AFTER_ANIMATING, &[]);
        #[cfg(feature = "test-delays")]
        dux_engine::delays::pause(dux_engine::delays::Site::Frame);
        let mut frame = scene.take()?;
        for s in [
            window::BEFORE_SYNCHRONIZING,
            window::AFTER_SYNCHRONIZING,
            window::BEFORE_RENDERING,
            window::AFTER_RENDERING,
        ] {
            o.emit(s, &[]);
        }
        if o.is_listened(window::FRAME_SWAPPED) {
            let me = self.0.clone();
            o.engine().later(move || {
                if let Some(o) = me.upgrade() {
                    o.emit(window::FRAME_SWAPPED, &[]);
                }
            });
        }
        let opacity = o.num(window::OPACITY).clamp(0.0, 1.0) as f32;
        if opacity < 1.0 {
            frame = fade(&frame, opacity);
        }
        Some(frame)
    }

    fn input(&self, event: InputEvent) -> bool {
        self.0.upgrade().is_some_and(|o| state(&o).scene.clone().input(&event))
    }

    fn drop_action(&self) -> u32 {
        self.0.upgrade().map_or(0, |o| state(&o).scene.drop_action())
    }

    fn event(&self, event: WindowEvent) {
        let Some(o) = self.0.upgrade() else { return };
        let s = state(&o);
        match event {
            WindowEvent::Shown => {
                let size = s.surface.window().map(|w| w.size());
                if let Some(size) = size.filter(|_| s.scene.size() == Size::default()) {
                    resized(&o, size);
                }
                if let Some(p) = s.surface.window().and_then(|w| w.position()) {
                    moved(&o, p);
                }
            }
            WindowEvent::Resized(size) => resized(&o, size),
            WindowEvent::Moved(p) => moved(&o, p),
            WindowEvent::ScaleChanged(scale) => s.scene.set_scale(scale),
            WindowEvent::ScreenChanged(id) => s.scene.set_screen(id),
            WindowEvent::StateChanged(now) => state_changed(&o, now),
            WindowEvent::ActiveChanged(on) => s.scene.set_active(on),
            WindowEvent::CloseRequested => {
                close(&o);
            }
            WindowEvent::DragFinished(action) => crate::drag::finished(&s.scene, action),
            WindowEvent::Closed => {
                drop(s.surface.0.take());
                crate::drag::abandoned(&s.scene);
            }
            WindowEvent::AccessAction { node, action } => crate::access::act(&s.scene, node, &action),
            WindowEvent::Hidden => {}
        }
    }

    fn accessibility_stopped(&self) {
        if let Some(o) = self.0.upgrade() {
            crate::access::stop(&state(&o).scene);
        }
    }

    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        self.0.upgrade().map(|o| crate::access::ask(&state(&o).scene))
    }
}

fn fade(f: &Frame, opacity: f32) -> Frame {
    let mut list = dux_scene::DisplayList::default();
    list.cmds.push(dux_scene::Cmd::Save { transform: dux_scene::Affine::default(), opacity });
    list.cmds.push(dux_scene::Cmd::List(f.list.clone()));
    list.cmds.push(dux_scene::Cmd::Restore);
    let clear = dux_scene::Color { a: f.clear.a * opacity, ..f.clear };
    Frame { list: Rc::new(list), size: f.size, clear }
}

fn resized(o: &Obj, size: Size) {
    let s = state(o);
    // An answer to one request while the next is on its way leaves the properties at what was asked for last.
    if s.surface.window().is_none_or(|w| w.size() == size) {
        o.set_quiet(window::WIDTH, size.w);
        o.set_quiet(window::HEIGHT, size.h);
    }
    s.scene.set_size(size);
}

fn moved(o: &Obj, p: Point) {
    let s = state(o);
    // As with the size: what was asked for last stays.
    if s.surface.window().and_then(|w| w.position()).is_none_or(|now| now == p) {
        o.set_quiet(window::X, p.x);
        o.set_quiet(window::Y, p.y);
        s.scene.set_origin(p);
    }
    let was = s.told_at.replace(p);
    if was.x != p.x {
        o.announce(window::X);
    }
    if was.y != p.y {
        o.announce(window::Y);
    }
}

/// The user maximized the window, or the desktop did.
fn state_changed(o: &Obj, now: WindowState) {
    let how = match now {
        WindowState::Normal => WINDOWED,
        WindowState::Minimized => MINIMIZED,
        WindowState::Maximized => MAXIMIZED,
        WindowState::Fullscreen => FULL_SCREEN,
    };
    let s = state(o);
    if !s.scene.is_visible() || s.scene.visibility() == how {
        return;
    }
    s.scene.set_visibility(how);
    s.following.set(true);
    o.set(window::VISIBILITY, f64::from(how));
    s.following.set(false);
}

fn add_data(o: &Obj, given: &Obj) {
    let s = o.state::<State>().unwrap();
    if item::is_laid_out(given) {
        item::add_data(s.scene.content(), given);
    } else if !s.resources.borrow().contains(given) {
        s.append(o, window::DATA, given);
    }
}

fn take_data(o: &Obj, given: &Obj) {
    let s = o.state::<State>().unwrap();
    if !item::take_child(s.scene.content(), given) {
        s.resources.borrow_mut().retain(|r| r != given);
    }
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        self.scene.set_owner(o);
        self.titled.set(dux_engine::qt_api::on_window_title(o, |o| _ = native(o, |w| w.set_title(&title(o)))));
        o.set_quiet(window::CONTENT_ITEM, Value::Object(self.scene.content().clone()));
        o.own(self.scene.content().clone());
        let me = o.downgrade();
        self.scene.watch(move |_, c| {
            let Some(o) = me.upgrade() else { return };
            let s = state(&o);
            match c {
                SceneChange::Size => {
                    let size = s.scene.size();
                    let (w, h) = s.told.replace((size.w, size.h));
                    if w != size.w {
                        o.announce(window::WIDTH);
                    }
                    if h != size.h {
                        o.announce(window::HEIGHT);
                    }
                }
                SceneChange::Visibility | SceneChange::Shown => {}
                SceneChange::Active => {
                    o.announce(window::ACTIVE);
                    crate::palette::active_changed(s.scene.content());
                    app::active_changed(o.engine());
                }
                SceneChange::FocusItem => o.announce(window::ACTIVE_FOCUS_ITEM),
                SceneChange::Screen => {
                    s.following.set(true);
                    o.set(window::SCREEN, Value::object(screens::object_of(&s.scene)));
                    s.following.set(false);
                }
                SceneChange::Scale => o.announce(window::DEVICE_PIXEL_RATIO),
            }
        });
        o.set_quiet(window::SCREEN, Value::object(screens::object_of(&self.scene)));
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if self.following.get() {
            return Some(value);
        }
        match slot {
            window::VISIBLE | window::VISIBILITY => {
                let how = match slot {
                    window::VISIBLE if !value.truthy() => HIDDEN,
                    window::VISIBLE => self.wanted.get().filter(|v| *v != HIDDEN).unwrap_or(WINDOWED),
                    _ => value.number() as u32,
                };
                if !o.is_complete() {
                    self.wanted.set(Some(how));
                } else if slot == window::VISIBILITY || self.scene.is_visible() != value.truthy() {
                    set_visibility(o, how);
                }
                return None;
            }
            window::WIDTH | window::HEIGHT if self.surface.window().is_some() => {
                let (w, h) = (o.num(window::WIDTH), o.num(window::HEIGHT));
                let n = value.number();
                resize(o, if slot == window::WIDTH { Size::new(n, h) } else { Size::new(w, n) });
                return None;
            }
            window::X | window::Y => {
                self.placed.set(true);
                if self.surface.window().is_none() {
                    return Some(value);
                }
                o.set_quiet(slot, value);
                self.scene.set_origin(position(o));
                place(o);
                return None;
            }
            window::TRANSIENT_PARENT => self.parent_set.set(true),
            window::PALETTE => {
                crate::palette::assign(o, slot, &value);
                return None;
            }
            _ => {}
        }
        Some(value)
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            window::TITLE => {
                native(o, |w| w.set_title(&title(o)));
            }
            window::X | window::Y => {
                self.told_at.set(position(o));
                self.scene.set_origin(position(o));
            }
            window::COLOR => self.scene.set_color(o.get(slot).as_color().unwrap_or_default()),
            window::OPACITY => self.scene.mark(),
            window::FLAGS => {
                native(o, |w| w.set_decorations(o.num(slot) as u32 & FRAMELESS == 0));
            }
            window::MINIMUM_WIDTH | window::MINIMUM_HEIGHT | window::MAXIMUM_WIDTH | window::MAXIMUM_HEIGHT => limit(o),
            window::TRANSIENT_PARENT => self.follow_parent(o),
            window::SCREEN if !self.following.get() => {
                self.scene.set_screen(o.obj(slot).and_then(|s| screens::id_of(&s)));
            }
            _ => {}
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot == window::PALETTE {
            crate::palette::assign(o, slot, &Value::Undefined);
        }
        slot == window::PALETTE
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            window::ACTIVE => Value::Bool(self.scene.is_active()),
            window::ACTIVE_FOCUS_ITEM => Value::object(self.scene.focus_item()),
            window::DEVICE_PIXEL_RATIO => Value::Number(self.scene.scale()),
            window::DATA => {
                let mut all = self.resources.borrow().clone();
                all.extend(item::children(self.scene.content()));
                Value::List(ObjList::copied(o, slot, all))
            }
            _ => o.get(slot),
        }
    }

    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        (slot == window::DATA).then_some(&Ends::Open { add: add_data, take: take_data })
    }

    fn append(&self, o: &Obj, slot: Slot, given: &Obj) -> bool {
        if slot != window::DATA {
            return false;
        }
        if item::is_laid_out(given) {
            item::set_parent_item(given, Some(self.scene.content()));
            return true;
        }
        if given.parent().is_none() {
            given.set_parent(Some(o));
        }
        self.resources.borrow_mut().push(given.clone());
        crate::handlers::belong(given, self.scene.content());
        true
    }

    fn complete(&self, o: &Obj) {
        if !self.parent_set.get()
            && let Some(p) = window_around(o)
        {
            o.set(window::TRANSIENT_PARENT, Value::Object(p));
        }
        if let Some(how) = self.wanted.take().filter(|v| *v != HIDDEN) {
            set_visibility(o, how);
        }
    }

    fn leaving(&self, o: &Obj) {
        dux_engine::qt_api::forget_window_title(o.engine(), self.titled.get());
        if let Some(w) = self.surface.0.take() {
            w.close();
        }
        crate::drag::abandoned(&self.scene);
        let (s, id) = self.parent_watch.take();
        s.unwatch(id);
    }
}

impl State {
    /// A window waits for its transient parent to be shown.
    fn follow_parent(&self, o: &Obj) {
        let (s, id) = self.parent_watch.take();
        s.unwatch(id);
        let above = o.obj(window::TRANSIENT_PARENT).map(|p| state(&p).scene.clone());
        self.scene.set_above(above.as_ref());
        let Some(s) = above else { return };
        let me = o.downgrade();
        let id = s.watch(move |s, c| {
            if let Some(o) = me.upgrade()
                && c == SceneChange::Shown
                && s.is_visible()
                && let Some(how) = state(&o).wanted.take()
            {
                set_visibility(&o, how);
            }
        });
        *self.parent_watch.borrow_mut() = (s.downgrade(), id);
    }
}

fn limit(o: &Obj) {
    let least = |a, b| (o.num(a), o.num(b).max(o.num(a)));
    let (w0, w1) = least(window::MINIMUM_WIDTH, window::MAXIMUM_WIDTH);
    let (h0, h1) = least(window::MINIMUM_HEIGHT, window::MAXIMUM_HEIGHT);
    let open = |n: f64| if n < LARGEST { n } else { f64::INFINITY };
    native(o, |w| w.set_limits(Size::new(w0, h0), Size::new(open(w1), open(h1))));
    resize(o, Size::new(o.num(window::WIDTH).clamp(w0, w1), o.num(window::HEIGHT).clamp(h0, h1)));
}

/// The properties change at once. Their signals wait until the desktop resized the window, if there is one.
fn resize(o: &Obj, size: Size) {
    if size == Size::new(o.num(window::WIDTH), o.num(window::HEIGHT)) {
        return;
    }
    if state(o).surface.window().is_none() {
        o.set(window::WIDTH, size.w);
        o.set(window::HEIGHT, size.h);
        return;
    }
    o.set_quiet(window::WIDTH, size.w);
    o.set_quiet(window::HEIGHT, size.h);
    native(o, |w| w.set_size(size));
}

/// The window an object was declared in.
fn window_around(o: &Obj) -> Option<Obj> {
    let mut at = o.parent();
    while let Some(p) = at {
        if p.is_class(&WINDOW) {
            return Some(p);
        }
        if is_item(&p) {
            return scene::of(&p)?.owner().filter(|w| w.is_class(&WINDOW));
        }
        at = p.parent();
    }
    None
}

/// `Window.width` and the others on an item: of whatever window it is in.
#[derive(Default)]
struct Attached {
    started: OnceCell<()>,
    /// The size those who listen know.
    told: Cell<(f64, f64)>,
    scene: RefCell<(WeakScene, u64)>,
}

pub(crate) fn scene_changed(me: &dux_engine::WeakObj, p: &Obj) {
    if let Some(o) = me.upgrade() {
        o.state::<Attached>().inspect(|a| a.follow(&o, scene::of(p)));
        for s in [
            attached::WINDOW,
            attached::VISIBILITY,
            attached::ACTIVE,
            attached::ACTIVE_FOCUS_ITEM,
            attached::CONTENT_ITEM,
            attached::WIDTH,
            attached::HEIGHT,
        ] {
            o.announce(s);
        }
    }
}

impl Attached {
    fn start(&self, o: &Obj) {
        let Some(p) = o.parent().filter(is_item) else { return };
        if self.started.set(()).is_err() {
            return;
        }
        self.follow(o, scene::of(&p));
        item::observe(&p, item::Watch::Window(o.downgrade()));
    }

    fn follow(&self, o: &Obj, s: Option<Scene>) {
        self.stop();
        self.told.set((o.num(attached::WIDTH), o.num(attached::HEIGHT)));
        let Some(s) = s else { return };
        let me = o.downgrade();
        let id = s.watch(move |_, c| {
            let Some(o) = me.upgrade() else { return };
            match c {
                SceneChange::Size => {
                    let now = (o.num(attached::WIDTH), o.num(attached::HEIGHT));
                    let Some(old) = o.state::<Self>().map(|a| a.told.replace(now)) else { return };
                    if old.0 != now.0 {
                        o.announce(attached::WIDTH);
                    }
                    if old.1 != now.1 {
                        o.announce(attached::HEIGHT);
                    }
                }
                SceneChange::Active => o.announce(attached::ACTIVE),
                SceneChange::Visibility => o.announce(attached::VISIBILITY),
                SceneChange::Shown => {}
                SceneChange::FocusItem => o.announce(attached::ACTIVE_FOCUS_ITEM),
                SceneChange::Screen | SceneChange::Scale => {}
            }
        });
        *self.scene.borrow_mut() = (s.downgrade(), id);
    }

    fn stop(&self) {
        let (s, id) = self.scene.take();
        s.unwatch(id);
    }
}

impl Native for Attached {
    fn complete(&self, o: &Obj) {
        if let Some(p) = o.parent().filter(|p| !is_item(p)) {
            p.warn("Window.window only supports types derived from Item");
        }
        self.start(o);
    }

    fn listened(&self, o: &Obj, _: dux_engine::SigId, _: bool) {
        self.start(o);
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        self.start(o);
        let s = o.parent().filter(is_item).and_then(|p| scene::of(&p));
        let owner = s.as_ref().and_then(Scene::owner);
        // Of the window's own property when it has one: that knows the size before the window is shown.
        let own = |name: &str, or: f64| owner.as_ref().and_then(|w| w.get_named(name)).unwrap_or(Value::Number(or));
        let size = s.as_ref().map(Scene::size).unwrap_or_default();
        match slot {
            attached::WINDOW => Value::object(s.and_then(|s| s.window_object())),
            attached::WIDTH => own("width", size.w),
            attached::HEIGHT => own("height", size.h),
            attached::VISIBILITY => own("visibility", s.map_or(0.0, |s| f64::from(s.visibility()))),
            attached::ACTIVE => Value::Bool(s.is_some_and(|s| s.is_active())),
            attached::ACTIVE_FOCUS_ITEM => Value::object(s.and_then(|s| s.focus_item())),
            attached::CONTENT_ITEM => Value::object(s.map(|s| s.content().clone())),
            _ => Value::Undefined,
        }
    }

    fn destroyed(&self, _: &Obj) {
        self.stop();
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Window", &WINDOW), ("CloseEvent", &CLOSE_EVENT)]);
    e.register("QtQuick.Window", &["QtQuick"], &[("Window", &WINDOW), ("CloseEvent", &CLOSE_EVENT)]);
}
