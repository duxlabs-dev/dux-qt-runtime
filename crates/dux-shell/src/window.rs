// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::{
    Engine, GLOBAL, Native, Obj, RELOADABLE, Rc, RefCell, Slot, Value, arg, class, config, geometry, global, values,
};
use crate::sandbox::types::{WINDOW as SANDBOXED, window as sandboxed};
use dux_engine::{WeakObj, qt_api};
use dux_quick::item;
use dux_quick::scene::{Client, Scene, SceneChange, WeakScene};
use dux_scene::{
    AccessTree, Frame, InputEvent, Rect, Size, WindowEvent, WindowHandler, WindowRole, WindowSpec, WindowState,
};
use geometry::{ATTACHED, mapped};
use std::{cell::Cell, time::Instant};

pub fn register(e: &Engine) {
    e.register("Quickshell", &[], &[("QsWindow", &WINDOW), ("FloatingWindow", &FLOATING), ("PopupWindow", &POPUP)]);
}
class! {
    CONTENT_ITEM "ProxyWindowContentItem": dux_quick::scene::ROOT_ITEM, mod content_item {
        qt: "ProxyWindowContentItem";
        kind: Kind::Abstract("");
    }
}
class! {
    FORMAT "QsSurfaceFormat", mod format {
        absent: ["objectName"];
        props {
            OPAQUE "opaque": Ty::Bool;
        }
    }
}
class! {
    pub(super) WINDOW "QsWindow": RELOADABLE, mod window {
        qt: "WindowInterface";
        kind: Kind::Abstract("base window");
        state: |o| Rc::new(Base::new(o));
        default: "data";
        attached: ATTACHED;
        props {
            CONTENT "contentItem": Ty::Object("Item"), flag::CONSTANT | flag::READONLY;
            VISIBLE "visible": Ty::Bool => Def::Bool(true);
            BACKING "backingWindowVisible": Ty::Bool, flag::READONLY;
            IMPLICIT_WIDTH "implicitWidth": Ty::Int => Def::Num(100.);
            IMPLICIT_HEIGHT "implicitHeight": Ty::Int => Def::Num(100.);
            WIDTH "width": Ty::Int => Def::Num(100.);
            HEIGHT "height": Ty::Int => Def::Num(100.);
            SCALE "devicePixelRatio": Ty::Real, flag::READONLY => Def::Num(1.);
            SCREEN "screen": Ty::Object("ShellScreen");
            TRANSFORM "windowTransform": Ty::Object(""), flag::READONLY;
            COLOR "color": Ty::Color => Def::Color(1., 1., 1., 1.);
            MASK "mask": Ty::Object("Region");
            FORMAT "surfaceFormat": Ty::Group(&FORMAT);
            UPDATES "updatesEnabled": Ty::Bool => Def::Bool(true);
            INPUT "inputOnly": Ty::Bool;
            DATA "data": Ty::List(""), flag::COMPUTED;
        }
        signals {
            FRAME_SWAPPED "frameSwapped";
            CLOSED "closed";
            LOST "resourcesLost";
            CONNECTED "windowConnected";
        }
        methods {
            "update" => |o, _| {
                if o.flag(UPDATES) && let Some(window) = handle(o) {
                    window.request_frame();
                }
                Ok(Value::Undefined)
            };
            "requestActivate" => |o, _| {
                if let Some(window) = handle(o) {
                    window.activate();
                }
                Ok(Value::Undefined)
            };
            "itemPosition" => |_, a| mapped(a, false);
            "itemRect" => |_, a| mapped(a, true);
            "mapFromItem" => |_, a| mapped(a, a.len() == 5 || matches!(a.get(1), Some(Value::Rect(_))));
        }
    }
}
class! {
    pub(super) FLOATING "FloatingWindow": WINDOW, mod floating {
        qt: "FloatingWindowInterface";
        state: |_| Rc::new(Floating::default());
        tells: true;
        props {
            TITLE "title": Ty::String;
            MIN "minimumSize": Ty::IntSize;
            MAX "maximumSize": Ty::IntSize;
            MINIMIZED "minimized": Ty::Bool;
            MAXIMIZED "maximized": Ty::Bool;
            FULLSCREEN "fullscreen": Ty::Bool;
            PARENT "parentWindow": Ty::Object("");
            APP "appId": Ty::String;
            FOREIGN "foreignParent": Ty::String;
        }
        methods {
            "startSystemMove" => |o, _| Ok(move_resize(o, None).into());
            "startSystemResize" => |o, a| Ok(move_resize(o, Some(arg(a, 0).number() as u32)).into());
        }
    }
}
/// A window of a worker, which the shell shows by its name where it likes. The shell lays it out by the size its content
/// asks for, so unlike a floating window it follows that while it shows, except while the shell sizes it.
#[derive(Default)]
pub(super) struct Sandboxed {
    /// The shell says so with the state of a maximized window.
    filled: Cell<bool>,
}
impl Sandboxed {
    fn follow(o: &Obj) {
        if o.state::<Self>().is_some_and(|s| !s.filled.get()) {
            // It can't be empty, and one without a size would leave its last frame showing.
            let side = |s| Value::from(o.num(s).max(1.));
            base(o).resize(o, &[(WIDTH, side(IMPLICIT_WIDTH)), (HEIGHT, side(IMPLICIT_HEIGHT))]);
        }
    }
}
impl Native for Sandboxed {
    fn begin(&self, o: &Obj) {
        o.set(COLOR, Value::Color(dux_scene::Color::TRANSPARENT));
    }
    fn complete(&self, o: &Obj) {
        crate::reload::after(o, present)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == sandboxed::NAME
            && let Some(w) = handle(o)
        {
            w.set_title(&o.string(s))
        }
    }
}
class! {
    HOSTED "HostedWindow": WINDOW, mod hosted {
        qt: "WindowInterface";
        kind: Kind::Abstract("");
    }
}
use self::window::*;
struct Base {
    scene: Scene,
    receiving: Cell<bool>,
    /// `screen` is being told where the window is, not where to go.
    placed: Cell<bool>,
    panel_output: Cell<Option<u64>>,
    /// Writes to `width` and `height` that are the window's own, still to come. Those of code are for the implicit ones.
    sizing: Cell<u8>,
    opening: Cell<bool>,
    awaiting_attach: Cell<bool>,
    /// Laid out and shown, from where on the size of a floating window is the user's.
    shown: Cell<bool>,
    /// What code asked for with `visible`, which itself tells whether it shows.
    wanted: Cell<bool>,
    /// The compositor has its first frame. Popups can't open from it before that.
    mapped: Cell<bool>,
    /// The platform had no window for it.
    refused: Cell<bool>,
    /// Popups and child windows, which show and hide with it.
    followers: RefCell<Vec<WeakObj>>,
    /// Its content is as large as the window. Before that a side counts only once it changed.
    sized: Cell<bool>,
    screens: RefCell<Option<(WeakObj, u64)>>,
    mask: RefCell<Option<(WeakObj, u64)>>,
    /// Where it takes input instead of in its `mask`.
    region: RefCell<Option<Vec<Rect>>>,
    handle: RefCell<Option<Rc<dyn dux_scene::Window>>>,
    /// Goes up when `handle` is replaced.
    number: Cell<u32>,
}
pub(super) fn handle(o: &Obj) -> Option<Rc<dyn dux_scene::Window>> {
    o.state::<Base>()?.handle.borrow().clone()
}
pub(super) fn is_mapped(o: &Obj) -> bool {
    base(o).mapped.get()
}
#[cfg(target_os = "linux")]
pub(super) fn is_refused(o: &Obj) -> bool {
    base(o).refused.get()
}
pub(super) fn has_keyboard(o: &Obj) -> bool {
    base(o).scene.has_keyboard()
}
fn move_resize(o: &Obj, edges: Option<u32>) -> bool {
    let Some(w) = handle(o) else { return false };
    if let Some(edges) = edges {
        w.start_resize(edges)
    } else {
        w.start_move()
    }
    true
}
/// A window for a config whose root is an item.
pub fn window_around(item: &Obj) -> Obj {
    let window = Obj::of(item.engine(), &FLOATING);
    for (to, from) in [(WIDTH, item::item::WIDTH), (HEIGHT, item::item::HEIGHT)] {
        window.set(if to == WIDTH { IMPLICIT_WIDTH } else { IMPLICIT_HEIGHT }, item.num(from).trunc());
    }
    item.set_parent(Some(&window));
    item::set_parent_item(item, window.obj(CONTENT).as_ref());
    window
}
/// A window for QML whose platform window the caller opens and keeps.
pub struct HostedWindow(Obj);

impl HostedWindow {
    pub fn new(engine: &Engine, screen: Option<u64>) -> Self {
        let o = Obj::of(engine, &HOSTED);
        o.set(COLOR, Value::Color(dux_scene::Color::TRANSPARENT));
        if let Some(screen) = screen.and_then(|id| crate::screens_with(engine, &[id]).pop()) {
            o.set(SCREEN, screen);
        }
        o.mark_complete();
        base(&o).scene.attach();
        Self(o)
    }

    pub fn scene(&self) -> &Scene {
        &base(&self.0).scene
    }

    pub fn handler(&self) -> Rc<dyn WindowHandler> {
        Rc::new(Surface::of(&self.0))
    }

    pub fn show(&self, window: Rc<dyn dux_scene::Window>) {
        let b = base(&self.0);
        let handler = Surface::of(&self.0);
        b.handle.replace(Some(window.clone()));
        dux_quick::backing::opened(&b.scene);
        self.0.set(SCALE, window.scale());
        handler.event(WindowEvent::Resized(window.size()));
        if let Some(pos) = window.position() {
            handler.event(WindowEvent::Moved(pos));
        }
        self.0.emit(CONNECTED, &[]);
        present(&self.0);
    }

    pub fn on_close_requested(&self, close: impl Fn() + 'static) {
        self.0.on(CLOSED, move |_, _| close());
    }

    pub fn end(&self) {
        if self.0.is_ending() {
            return;
        }
        let b = base(&self.0);
        if let Some(window) = b.handle.take() {
            window.set_ime(None);
        }
        self.0.set(BACKING, false);
        b.scene.set_visibility(0);
        b.scene.detach();
        self.0.destroy();
    }
}

impl Drop for HostedWindow {
    fn drop(&mut self) {
        self.end();
    }
}

pub(super) fn surface_closed(o: &Obj) {
    if let Some(settle) = &config(o).surface_closed {
        settle();
    }
}

/// The `data` of a window is that of its content item, also for scripts that change it.
pub(super) fn content_data(o: &Obj, content: Slot) -> Value {
    o.obj(content).map(|c| c.get(item::item::DATA)).unwrap_or_default()
}
impl Native for Base {
    fn ignores_declared(&self) -> bool {
        true
    }

    fn begin(&self, o: &Obj) {
        self.scene.set_owner(o);
        self.scene.set_color(o.get(COLOR).as_color().unwrap());
        let content = self.scene.content().clone();
        o.own(content.clone());
        o.set_quiet(CONTENT, content);
        let e = o.engine();
        if let Ok(g) = e.singleton(&e.native_type(&GLOBAL)) {
            let weak = o.downgrade();
            let id = g.on(dux_engine::SigId::changed(global::SCREENS), move |g, _| {
                if let Some(o) = weak.upgrade() {
                    select_screen(&o, g)
                }
            });
            self.screens.replace(Some((g.downgrade(), id)));
            select_screen(o, &g)
        }
    }
    fn leaving(&self, o: &Obj) {
        if o.stored_flag(BACKING) {
            surface_closed(o);
        }
        for (weak, id) in [self.screens.take(), self.mask.take()].into_iter().flatten() {
            weak.disconnect(id);
        }
        let window = self.handle.take();
        if let Some(w) = window {
            w.close()
        }
    }
    fn append(&self, o: &Obj, s: Slot, child: &Obj) -> bool {
        if s == DATA
            && let Some(content) = o.obj(CONTENT)
        {
            dux_engine::create::append(&content, item::item::DATA, child)
        }
        s == DATA
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == DATA { content_data(o, CONTENT) } else { Value::Undefined }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        let (implicit, name, better) = match s {
            WIDTH => (IMPLICIT_WIDTH, "width", "implicitWidth"),
            HEIGHT => (IMPLICIT_HEIGHT, "height", "implicitHeight"),
            SCREEN => {
                let output = v.as_object().as_ref().and_then(crate::screen_id);
                let screen = if v.is_nullish() { some_screen(o) } else { v };
                if self.placed.get() || !o.is_class(&crate::panel::PANEL) {
                    return Some(screen);
                }
                if self.panel_output.replace(output) != output
                    && screen.same(&o.stored_value(SCREEN))
                    && let Some(w) = handle(o)
                {
                    w.set_screen(output);
                }
                return Some(screen);
            }
            VISIBLE => {
                self.wanted.set(v.truthy());
                if o.is_class(&HOSTED) {
                    return Some(v);
                }
                if pending_popup(o) {
                    o.set_quiet(VISIBLE, v);
                    return None;
                }
                if !o.is_complete() || !crate::reload::ready(o) {
                    return (!o.is_class(&POPUP) && !waits_for_parent(o)).then_some(v);
                }
                present(o);
                return None;
            }
            _ => return Some(v),
        };
        if let Some(left) = self.sizing.get().checked_sub(1) {
            self.sizing.set(left);
            return Some(v);
        }
        o.set(implicit, v);
        o.warn(&format!("Setting `{name}` is deprecated. Set `{better}` instead."));
        None
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        match s {
            BACKING => backing_changed(o),
            // Once a window like any other shows, its size is the user's.
            IMPLICIT_WIDTH | IMPLICIT_HEIGHT if o.is_class(&FLOATING) && self.shown.get() => {}
            IMPLICIT_WIDTH | IMPLICIT_HEIGHT if handle(o).is_some() && o.is_class(&crate::panel::PANEL) => {
                crate::panel::implicit_changed(o, s, old.number())
            }
            IMPLICIT_WIDTH | IMPLICIT_HEIGHT if o.is_class(&SANDBOXED) => Sandboxed::follow(o),
            IMPLICIT_WIDTH => self.resize(o, &[(WIDTH, o.get(s))]),
            IMPLICIT_HEIGHT => self.resize(o, &[(HEIGHT, o.get(s))]),
            WIDTH | HEIGHT => {
                let size = size(o);
                let had = self.scene.size();
                self.scene.set_size(match s {
                    _ if self.sized.get() => size,
                    WIDTH => Size::new(size.w, had.h),
                    _ => Size::new(had.w, size.h),
                });
                if !self.receiving.get()
                    && !o.is_class(&crate::panel::PANEL)
                    && !o.is_class(&HOSTED)
                    && let Some(w) = handle(o)
                    && w.size() != size
                {
                    w.set_size(size)
                }
            }
            SCREEN => {
                self.scene.set_screen(screen_id(o));
                if !self.placed.take() {
                    change_screen(o)
                }
                take_scale(o)
            }
            SCALE => self.scene.set_scale(o.num(SCALE)),
            COLOR => self.scene.set_color(o.get(COLOR).as_color().unwrap()),
            VISIBLE if o.is_complete() && crate::reload::ready(o) => present(o),
            UPDATES if o.flag(UPDATES) => {
                if let Some(w) = handle(o) {
                    w.request_frame()
                }
            }
            MASK => {
                if let Some((w, id)) = self.mask.take() {
                    w.disconnect(id);
                }
                if let Some(r) = o.obj(MASK) {
                    let weak = o.downgrade();
                    let id = r.on(geometry::region::CHANGED, move |_, _| {
                        if let Some(o) = weak.upgrade()
                            && let Some(w) = handle(&o)
                        {
                            w.set_input_region(region(&o))
                        }
                    });
                    self.mask.replace(Some((r.downgrade(), id)));
                }
                if let Some(w) = handle(o) {
                    w.set_input_region(region(o))
                }
            }
            _ => {}
        }
    }
}
fn region(o: &Obj) -> Option<Vec<Rect>> {
    let own = base(o).region.borrow().clone();
    own.or_else(|| o.obj(MASK).as_ref().map(crate::region::rectangles))
}
/// `None` for what its `mask` says.
#[cfg(target_os = "linux")]
pub(super) fn set_region(o: &Obj, to: Option<Vec<Rect>>) {
    let b = base(o);
    if *b.region.borrow() == to {
        return;
    }
    b.region.replace(to);
    if let Some(w) = handle(o) {
        w.set_input_region(region(o))
    }
}
fn some_screen(o: &Obj) -> Value {
    let e = o.engine();
    let Ok(g) = e.singleton(&e.native_type(&GLOBAL)) else { return Value::Null };
    let mut screens = values(&g, &g.get(global::SCREENS));
    let own = o.get(SCREEN);
    match handle(o).and_then(|_| screens.iter().position(|v| v.same(&own))) {
        Some(at) => screens.swap_remove(at),
        None => screens.into_iter().next().unwrap_or(Value::Null),
    }
}
fn select_screen(o: &Obj, g: &Obj) {
    // An output that comes back can take its windows before it is among the screens.
    let entered = base(o).scene.screen().and_then(|id| crate::screens_with(o.engine(), &[id]).pop());
    if let Some(screen) = entered {
        tell_screen(o, screen.into());
        return take_scale(o);
    }
    let screens = values(g, &g.get(global::SCREENS));
    let current = o.get(SCREEN);
    if screens.iter().any(|v| v.same(&current)) {
        return take_scale(o);
    }
    if o.is_class(&crate::panel::PANEL)
        && let Some(screen) = current.as_object()
    {
        let weak = o.downgrade();
        screen.on(crate::screen::DESTROYED, move |gone, _| {
            let Some(panel) = weak.upgrade().filter(|p| !p.is_ending()) else { return };
            if panel.obj(SCREEN).as_ref() == Some(gone) {
                panel.set(SCREEN, Value::Null);
            }
        });
        return;
    }
    tell_screen(o, screens.first().cloned().unwrap_or(Value::Null));
    take_scale(o)
}
fn tell_screen(o: &Obj, screen: Value) {
    let b = base(o);
    let old = b.placed.replace(true);
    o.set(SCREEN, screen);
    b.placed.set(old)
}
/// A layer surface stays on the output it was made for. Remap a visible panel without reporting a close.
fn change_screen(o: &Obj) {
    let (b, screen) = (base(o), screen_id(o));
    let Some(w) = handle(o).filter(|_| screen.is_some()) else { return };
    if !o.is_class(&crate::panel::PANEL) || !b.shown.get() {
        return w.set_screen(screen);
    }
    b.wanted.set(false);
    present(o);
    if o.is_ending() {
        return;
    }
    // The old layer surface takes its anchored popups with it. The panel itself survives.
    let followers = b.followers.borrow().clone();
    for menu in followers.iter().filter_map(WeakObj::upgrade) {
        if menu.is_class(&POPUP)
            && !menu.is_ending()
            && menu.obj(popup::PARENT).as_ref() == Some(o)
            && base(&menu).wanted.get()
        {
            close_requested(&menu);
        }
    }
    if o.is_ending() {
        return;
    }
    w.set_screen(screen_id(o));
    b.wanted.set(true);
    present(o)
}
/// A window has a scale of its own, which can be a fraction where its screen only tells a whole number.
fn take_scale(o: &Obj) {
    let own = handle(o).map(|w| w.scale());
    if let Some(scale) = own.or_else(|| Some(config(o).platform.as_ref()?.window_scale(screen_id(o)))) {
        o.set(SCALE, scale)
    }
}
#[derive(Default)]
struct Floating {
    titled: Cell<u64>,
    parent: RefCell<Option<WeakObj>>,
}
impl Floating {
    fn follow_parent(&self, o: &Obj) {
        self.forget_parent(o);
        let p = o.obj(floating::PARENT).filter(|p| p.is_class(&WINDOW));
        base(o).scene.set_above(p.as_ref().map(|p| &base(p).scene));
        let Some(p) = p else { return };
        follow(o, &p);
        self.parent.replace(Some(p.downgrade()));
    }
    fn forget_parent(&self, o: &Obj) {
        if let Some(p) = self.parent.take().and_then(|p| p.upgrade()) {
            unfollow(o, &p)
        }
    }
}
fn follow(o: &Obj, parent: &Obj) {
    base(parent).followers.borrow_mut().push(o.downgrade())
}
fn unfollow(o: &Obj, parent: &Obj) {
    if let Some(b) = parent.state::<Base>() {
        b.followers.borrow_mut().retain(|f| f.upgrade().is_some_and(|f| f != *o))
    }
}
fn present_followers(o: &Obj) {
    let followers = base(o).followers.borrow().clone();
    for f in followers.iter().filter_map(WeakObj::upgrade) {
        if f.is_complete() && !f.is_ending() && crate::reload::ready(&f) {
            present(&f)
        }
    }
}
/// A child window shows once its parent does, and goes with it.
fn waits_for_parent(o: &Obj) -> bool {
    match () {
        () if o.is_class(&POPUP) => parent_window(o).is_none(),
        () if o.is_class(&FLOATING) => {
            o.obj(floating::PARENT).is_some_and(|p| p.is_class(&WINDOW) && !p.stored_flag(BACKING))
        }
        () => false,
    }
}
fn title(o: &Obj) -> String {
    qt_api::window_title(o.engine(), &o.string(floating::TITLE))
}
impl Native for Floating {
    fn ignores_declared(&self) -> bool {
        true
    }

    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == floating::PARENT {
            self.follow_parent(o);
            if o.is_complete() && crate::reload::ready(o) && !base(o).shown.get() {
                present(o);
            }
        }
        if let Some(w) = handle(o)
            && !base(o).receiving.get()
        {
            match s {
                floating::TITLE => w.set_title(&title(o)),
                floating::MIN | floating::MAX => {
                    let (min, max) = limits(o);
                    w.set_limits(min, max);
                    let within = |n: f64, min: f64, max: f64| Value::Number(n.clamp(min, max));
                    let now = size(o);
                    base(o).resize(o, &[(WIDTH, within(now.w, min.w, max.w)), (HEIGHT, within(now.h, min.h, max.h))]);
                }
                floating::MAXIMIZED | floating::MINIMIZED | floating::FULLSCREEN => w.set_state(window_state(o)),
                _ => {}
            }
        }
        if o.is_complete()
            && matches!(
                s,
                VISIBLE
                    | SCREEN
                    | floating::TITLE
                    | floating::MAXIMIZED
                    | floating::MINIMIZED
                    | floating::FULLSCREEN
                    | floating::PARENT
                    | floating::APP
            )
        {
            crate::wayland::sync(o)
        }
    }
    fn announced(&self, o: &Obj, slot: Slot) {
        if !matches!(slot, floating::MINIMIZED | floating::MAXIMIZED | floating::FULLSCREEN) || o.is_ending() {
            return;
        }
        if !base(o).receiving.get() {
            update_visibility(o);
        }
    }
    fn leaving(&self, o: &Obj) {
        self.forget_parent(o);
        qt_api::forget_window_title(o.engine(), self.titled.get());
        crate::wayland::forget(o)
    }

    fn begin(&self, o: &Obj) {
        o.set_quiet(floating::MAX, Value::IntSize(Size { w: 16777215., h: 16777215. }));
        self.titled.set(qt_api::on_window_title(o, |o| {
            if let Some(w) = handle(o) {
                w.set_title(&title(o))
            }
        }))
    }
    fn complete(&self, o: &Obj) {
        if waits_for_parent(o) {
            o.set_quiet(VISIBLE, false);
        }
        crate::wayland::sync(o);
        crate::reload::after(o, present)
    }
}

class! {
    pub(super) POPUP "PopupWindow": WINDOW, mod popup {
        qt: "ProxyPopupWindow";
        state: |_| Rc::new(Popup::default());
        props {
            PARENT "parentWindow": Ty::Object("");
            X "relativeX": Ty::Int;
            Y "relativeY": Ty::Int;
            ANCHOR "anchor": Ty::Group(&geometry::ANCHOR);
            GRAB "grabFocus": Ty::Bool;
        }
    }
}
#[derive(Default)]
struct Popup {
    pending: Cell<bool>,
    parent: RefCell<Option<(WeakObj, u64)>>,
    keyboard: RefCell<Option<(WeakScene, u64, bool)>>,
    press: Cell<Option<u64>>,
    /// Whether the platform's window takes the keyboard, and the press that is for.
    opened: Cell<(bool, Option<u64>)>,
}
impl Popup {
    fn grab(&self, o: &Obj) -> (bool, Option<u64>) {
        (o.flag(popup::GRAB), self.press.get())
    }
}

/// The press that the popup has its grab from, in the platform's numbers. Without it, it is the last there was.
#[cfg(target_os = "linux")]
pub(super) fn set_press(o: &Obj, press: Option<u64>) {
    if let Some(p) = o.state::<Popup>() {
        p.press.set(press)
    }
}

fn pending_popup(o: &Obj) -> bool {
    o.state::<Popup>().is_some_and(|p| p.pending.get())
}

impl Popup {
    fn detach(&self, o: &Obj) {
        let Some((weak, id, grab)) = self.keyboard.take() else { return };
        let parent = weak.upgrade();
        if let Some(p) = &parent {
            p.unwatch(id);
        }
        let scene = &base(o).scene;
        scene.set_active(false);
        scene.set_popup_parent(None, false);
        if grab && let Some(p) = parent {
            // As in Qt, where a panel waits for the compositor to tell of the mouse.
            p.take_from_popup(!o.obj(popup::PARENT).is_some_and(|w| w.is_class(&crate::panel::PANEL)));
        }
    }

    fn attach(&self, o: &Obj) {
        self.detach(o);
        if !o.flag(BACKING) || o.is_ending() {
            return;
        }
        let Some(p) = o.obj(popup::PARENT) else { return };
        let Some(parent) = p.state::<Base>().map(|b| b.scene.clone()).or_else(|| dux_quick::window::scene_of(&p))
        else {
            return;
        };
        if parent == base(o).scene {
            return;
        }
        let grab = o.flag(popup::GRAB);
        let weak = o.downgrade();
        let id = parent.watch(move |p, change| {
            if change == SceneChange::Active
                && let Some(o) = weak.upgrade()
            {
                base(&o).scene.set_focused(grab && p.is_active());
            }
        });
        self.keyboard.replace(Some((parent.downgrade(), id, grab)));
        if grab {
            parent.lend_to_popup();
        }
        if o.flag(BACKING) && !o.is_ending() {
            let scene = &base(o).scene;
            scene.set_popup_parent(Some(&parent), grab);
            scene.set_focused(grab && parent.is_active());
        }
    }
}
impl Native for Popup {
    fn complete(&self, o: &Obj) {
        if !crate::reload::ready(o) {
            return crate::reload::after(o, present);
        }
        self.pending.set(true);
        o.set_quiet(VISIBLE, base(o).wanted.get());
        let weak = o.downgrade();
        o.engine().later(move || {
            let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) else { return };
            o.state::<Popup>().unwrap().pending.set(false);
            o.set_quiet(VISIBLE, false);
            present(&o);
        });
    }
    fn leaving(&self, o: &Obj) {
        self.detach(o);
        if let Some((w, closed)) = self.parent.take()
            && let Some(p) = w.upgrade()
        {
            p.disconnect(closed);
            unfollow(o, &p);
        }
    }
    fn begin(&self, o: &Obj) {
        o.set_quiet(VISIBLE, false);
        base(o).wanted.set(false);
        let weak = o.downgrade();
        let a = o.group(popup::ANCHOR).unwrap();
        a.on(geometry::anchor::UPDATED, move |a, _| {
            if let Some(o) = weak.upgrade() {
                let r = a.group(geometry::anchor::RECT).unwrap();
                o.set_together(&[
                    (popup::PARENT, a.get(geometry::anchor::WINDOW)),
                    (popup::X, r.get(geometry::area::X)),
                    (popup::Y, r.get(geometry::area::Y)),
                ]);
                if let Some(w) = handle(&o) {
                    w.reposition_popup(geometry::popup_anchor(a), Size { w: o.num(WIDTH), h: o.num(HEIGHT) })
                }
            }
        });
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        let Some(a) = o.group(popup::ANCHOR) else { return };
        match s {
            popup::PARENT => {
                self.leaving(o);
                a.set(geometry::anchor::WINDOW, o.get(s));
                if let Some(parent) = o.obj(s)
                    && parent.is_class(&WINDOW)
                {
                    follow(o, &parent);
                    // It returns with a parent that was hidden, but not with one that the user or the compositor closed.
                    let weak = o.downgrade();
                    let closed = parent.on(CLOSED, move |_, _| {
                        if let Some(o) = weak.upgrade().filter(|o| base(o).wanted.get()) {
                            close_requested(&o)
                        }
                    });
                    self.parent.replace(Some((parent.downgrade(), closed)));
                }
                if o.flag(BACKING) {
                    self.attach(o);
                }
                if o.is_complete() && crate::reload::ready(o) {
                    present(o)
                }
            }
            popup::GRAB => self.attach(o),
            popup::X | popup::Y => {
                if let Some(r) = a.group(geometry::anchor::RECT) {
                    r.set(if s == popup::X { geometry::area::X } else { geometry::area::Y }, o.get(s))
                }
            }
            _ => {}
        }
    }
}

pub(super) fn resize(o: &Obj, side: Slot, to: f64) {
    base(o).resize(o, &[(side, to.into())])
}
fn base(o: &Obj) -> &Base {
    o.state().unwrap()
}
impl Base {
    fn resize(&self, o: &Obj, to: &[(Slot, Value)]) {
        self.sizing.set(to.len() as u8);
        o.set_together(to);
        self.sizing.set(0);
    }
    fn attach_panel(&self) {
        if self.awaiting_attach.take() && self.shown.get() {
            self.scene.attach();
        }
    }
    fn size_content(&self, o: &Obj) {
        self.sized.set(true);
        self.scene.set_size(size(o))
    }
    fn new(o: &Obj) -> Self {
        let scene = Scene::detached(o.engine(), &CONTENT_ITEM);
        scene.set_client(Rc::new(Surface(o.downgrade(), 0)));
        Self {
            scene,
            handle: RefCell::default(),
            number: Cell::default(),
            receiving: Cell::new(false),
            placed: Cell::new(false),
            panel_output: Cell::new(None),
            sizing: Cell::new(0),
            opening: Cell::new(false),
            awaiting_attach: Cell::new(false),
            shown: Cell::default(),
            wanted: Cell::new(true),
            mapped: Cell::default(),
            refused: Cell::default(),
            followers: RefCell::default(),
            sized: Cell::default(),
            screens: RefCell::default(),
            mask: RefCell::default(),
            region: RefCell::default(),
        }
    }
}
/// With the number of the platform's window that it is for.
pub(super) struct Surface(WeakObj, u32);
impl Surface {
    pub fn of(o: &Obj) -> Self {
        Self(o.downgrade(), o.state::<Base>().map_or(0, |b| b.number.get()))
    }
    /// Unless there is another window by now: what is still to come of the one before is not about that.
    fn told(&self) -> Option<Obj> {
        self.0.upgrade().filter(|o| base(o).number.get() == self.1)
    }
}
impl Client for Surface {
    // Before a QsWindow has a window, focus belongs to the scopes inside its content. It has one as soon as it is to
    // be visible, which is before the first frame, and keeps it while it is hidden.
    fn content_attached(&self) -> bool {
        self.0.upgrade().is_some_and(|o| handle(&o).is_some())
    }
    fn close_requested(&self) {
        if let Some(o) = self.0.upgrade() {
            close_requested(&o)
        }
    }
    fn window(&self) -> Option<Rc<dyn dux_scene::Window>> {
        handle(&self.0.upgrade()?)
    }
    fn request_frame(&self) {
        if let Some(o) = self.0.upgrade()
            && o.flag(UPDATES)
            && let Some(w) = handle(&o)
        {
            w.request_frame()
        }
    }
}
fn size(o: &Obj) -> Size {
    Size::new(o.num(WIDTH), o.num(HEIGHT))
}
// A fixed-size dialog updates its minimum and maximum in separate bindings.
// The platform may commit each change. Enforce the same minimum as resize,
// without writing the intermediate value back to the QML maximum.
fn limits(o: &Obj) -> (Size, Size) {
    let min = limit(o, floating::MIN);
    let max = limit(o, floating::MAX);
    (min, Size::new(max.w.max(min.w), max.h.max(min.h)))
}

fn limit(o: &Obj, s: Slot) -> Size {
    let Some(v) = o.get(s).as_size() else { return Size::default() };
    let dimension = |n: f64| if n >= 16777215. { f64::INFINITY } else { n.max(0.) };
    Size::new(dimension(v.w), dimension(v.h))
}
fn screen_id(o: &Obj) -> Option<u64> {
    crate::screen_id(&o.obj(SCREEN)?)
}
fn window_state(o: &Obj) -> WindowState {
    if o.flag(floating::MINIMIZED) {
        WindowState::Minimized
    } else if o.flag(floating::FULLSCREEN) {
        WindowState::Fullscreen
    } else if o.flag(floating::MAXIMIZED) {
        WindowState::Maximized
    } else {
        WindowState::Normal
    }
}
fn visibility(state: WindowState) -> u32 {
    match state {
        WindowState::Normal => 2,
        WindowState::Minimized => 3,
        WindowState::Maximized => 4,
        WindowState::Fullscreen => 5,
    }
}

fn update_visibility(o: &Obj) {
    let scene = &base(o).scene;
    if !scene.is_visible() {
        return;
    }
    let next = visibility(window_state(o));
    if scene.visibility() == next {
        return;
    }
    scene.set_visibility(next);
    if !o.is_ending() && o.stored_flag(VISIBLE) && scene.visibility() == next {
        o.announce(VISIBLE);
    }
}

fn parent_window(o: &Obj) -> Option<Rc<dyn dux_scene::Window>> {
    let p = o.obj(popup::PARENT)?;
    if p.is_class(&WINDOW) {
        if !base(&p).mapped.get() {
            return None;
        }
        handle(&p)
    } else {
        dux_quick::window::scene_of(&p)?.client().window()
    }
}
fn spec(o: &Obj) -> Option<WindowSpec> {
    if o.is_class(&POPUP) {
        return Some(WindowSpec {
            role: WindowRole::Popup {
                parent: parent_window(o)?,
                anchor: geometry::popup_anchor(&o.group(popup::ANCHOR)?),
                grab: o.flag(popup::GRAB),
                press: o.state::<Popup>().and_then(|p| p.press.get()),
            },
            app_id: config(o).app_id.clone(),
            title: String::new(),
            size: size(o),
            min: Size::default(),
            max: Size::new(f64::INFINITY, f64::INFINITY),
            screen: screen_id(o),
            flags: 9 | 0x800,
            decorations: false,
            own_frame: false,
            transparent: true,
            state: WindowState::Normal,
        });
    }

    if o.is_class(&crate::panel::PANEL) {
        return Some(WindowSpec {
            role: WindowRole::Layer(crate::panel::spec(o)),
            app_id: config(o).app_id.clone(),
            title: String::new(),
            size: size(o),
            min: Size::default(),
            max: Size::new(f64::INFINITY, f64::INFINITY),
            screen: base(o).panel_output.get(),
            flags: 1 | 0x800,
            decorations: false,
            own_frame: false,
            transparent: !o.group(window::FORMAT).unwrap().flag(format::OPAQUE),
            state: WindowState::Normal,
        });
    }
    if o.is_class(&SANDBOXED) {
        return Some(WindowSpec {
            role: WindowRole::Toplevel { parent: None },
            app_id: crate::sandbox::SURFACE_APP_ID.into(),
            title: o.string(sandboxed::NAME).to_string(),
            size: size(o),
            min: Size::default(),
            max: Size::new(f64::INFINITY, f64::INFINITY),
            screen: None,
            flags: 1 | 0x800,
            decorations: false,
            own_frame: false,
            transparent: true,
            state: WindowState::Normal,
        });
    }
    let app = o.string(floating::APP);
    let (min, max) = limits(o);
    Some(WindowSpec {
        role: WindowRole::Toplevel { parent: o.obj(floating::PARENT).as_ref().and_then(handle) },
        app_id: if app.is_empty() { config(o).app_id.clone() } else { app.to_string() },
        title: title(o),
        size: size(o),
        min,
        max,
        screen: screen_id(o),
        flags: 1,
        decorations: true,
        own_frame: draws_frames(o),
        transparent: !o.group(window::FORMAT).unwrap().flag(format::OPAQUE),
        state: window_state(o),
    })
}
/// The variable is about Qt's own frame. Qt still asks the compositor for one.
fn draws_frames(o: &Obj) -> bool {
    config(o).env.get("QT_WAYLAND_DISABLE_WINDOWDECORATION").is_none_or(|v| v == "0" || v.is_empty())
}

pub(super) fn finish_panel(o: &Obj) {
    if !crate::reload::ready(o) {
        return crate::reload::after(o, present);
    }
    base(o).awaiting_attach.set(true);
    let weak = o.downgrade();
    let engine = o.engine().downgrade();
    o.engine().later(move || {
        let Some(engine) = engine.upgrade() else { return };
        engine.after_turn(move || {
            let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) else { return };
            base(&o).attach_panel();
        });
    });
    present(o)
}

pub(super) fn present(o: &Obj) {
    let b = base(o);
    if o.is_ending() || b.opening.get() || pending_popup(o) {
        return;
    }
    let shows = || b.wanted.get() && !waits_for_parent(o);
    if shows() {
        if !b.awaiting_attach.get() {
            b.scene.attach();
        }
        // The compositor decides on a panel's.
        if !o.is_class(&crate::panel::PANEL) {
            b.size_content(o)
        }
        // Its size can depend on the layout of its content.
        if !b.shown.get() {
            dux_quick::polish::flush(o.engine());
            if o.is_ending() || b.shown.get() {
                return;
            }
        }
    }
    if !shows() {
        b.shown.set(false);
        let mapped = b.mapped.replace(false);
        b.scene.set_inactive();
        b.scene.set_visibility(0);
        if let Some(w) = handle(o) {
            w.hide()
        }
        crate::panel::keyboard_left(o);
        if mapped {
            crate::panel::mapping_changed(o);
        }
        tell(o, false);
        if !o.is_class(&FLOATING) && !o.is_ending() && !b.shown.get() {
            b.scene.detach();
        }
        return;
    }
    b.scene.set_visibility(if o.is_class(&FLOATING) { visibility(window_state(o)) } else { 2 });
    if let Some(p) = o.state::<Popup>()
        && !b.shown.get()
        && p.opened.replace(p.grab(o)) != p.grab(o)
        && let Some(window) = b.handle.take()
    {
        // It is only asked for when a window is opened.
        b.number.set(b.number.get() + 1);
        window.close()
    }
    if handle(o).is_none() {
        if o.is_class(&HOSTED) {
            return;
        }
        let Some(platform) = &config(o).platform else { return asked(o) };
        let Some(spec) = spec(o) else { return };
        b.opening.set(true);
        let opened = platform.open(spec, Rc::new(Surface::of(o)));
        b.opening.set(false);
        b.refused.set(opened.is_err());
        let w = match opened {
            Ok(w) => w,
            Err(e) => {
                o.warn(&format!("Cannot open window: {e}"));
                return asked(o);
            }
        };
        if o.is_ending() {
            w.close();
            return;
        }
        b.handle.replace(Some(w.clone()));
        if let Some(at) = w.position() {
            b.scene.set_origin(at);
        }
        dux_quick::backing::opened(&b.scene);
        o.set(SCALE, w.scale());
        // It isn't visible yet when this is told.
        o.set_quiet(VISIBLE, false);
        o.emit(CONNECTED, &[]);
    } else if !b.shown.get() && !o.is_class(&FLOATING) && !o.is_class(&HOSTED) {
        // Qt makes a new one each time.
        o.emit(CONNECTED, &[]);
    }
    if o.is_ending() || !b.wanted.get() {
        return;
    }
    if waits_for_parent(o) {
        if o.is_class(&POPUP) {
            popup_refused(o);
        }
        return;
    }
    let Some(w) = handle(o) else { return };
    w.set_input_region(region(o));
    if o.is_class(&POPUP)
        && let Some(a) = o.group(popup::ANCHOR)
    {
        w.reposition_popup(geometry::popup_anchor(&a), size(o))
    }
    crate::wayland::blur(o);
    b.shown.set(true);
    w.show();
    w.request_frame();
    tell(o, true);
}

fn popup_refused(o: &Obj) {
    tell(o, true);
    if o.is_ending() || !o.stored_flag(VISIBLE) {
        return;
    }
    o.set_quiet(VISIBLE, false);
    o.set(BACKING, false);
    if o.is_ending() {
        return;
    }
    close_requested(o);
    if !o.is_ending() && !o.stored_flag(VISIBLE) {
        o.announce(VISIBLE)
    }
}

/// Without a window to show, `visible` is what code asked for.
fn asked(o: &Obj) {
    if !o.stored_flag(VISIBLE) {
        o.set_quiet(VISIBLE, true);
        visible_changed(o)
    }
}

fn visible_changed(o: &Obj) {
    o.announce(VISIBLE);
    if o.is_class(&FLOATING) && !o.is_ending() {
        crate::wayland::sync(o)
    }
}

/// It shows from now on, or doesn't any more: both properties say so before either is told, and what follows it comes
/// between them.
fn tell(o: &Obj, on: bool) {
    if o.is_class(&HOSTED) {
        if !on {
            o.set(BACKING, false)
        }
        return;
    }
    let (visible, backing) = (o.stored_flag(VISIBLE) != on, o.stored_flag(BACKING) != on);
    o.set_quiet(VISIBLE, on);
    if backing {
        o.set_quiet(BACKING, on);
        backing_changed(o);
    }
    if visible {
        visible_changed(o)
    }
    if (visible || backing) && !o.is_ending() {
        present_followers(o)
    }
    if backing && !o.is_ending() && o.stored_flag(BACKING) == on {
        o.announce(BACKING)
    }
}

fn backing_changed(o: &Obj) {
    if !o.stored_flag(BACKING) {
        surface_closed(o)
    }
    if let Some(p) = o.state::<Popup>() {
        p.attach(o)
    }
}

impl WindowHandler for Surface {
    fn can_prepare_frame(&self) -> bool {
        self.told().is_some_and(|o| {
            o.flag(INPUT) || (!o.is_listened(FRAME_SWAPPED) && dux_quick::backing::can_prepare_frame(&base(&o).scene))
        })
    }

    fn frame(&self, now: Instant) -> Option<Frame> {
        let o = self.told()?;
        if !o.flag(UPDATES) || o.flag(INPUT) {
            return None;
        }
        if !base(&o).sized.get() {
            base(&o).size_content(&o)
        }
        let frame = base(&o).scene.frame(now)?;
        if o.is_listened(FRAME_SWAPPED) {
            let window = self.0.clone();
            o.engine().later(move || {
                if let Some(o) = window.upgrade().filter(|o| !o.is_ending()) {
                    o.emit(FRAME_SWAPPED, &[]);
                }
            });
        }
        Some(frame)
    }
    fn input(&self, event: InputEvent) -> bool {
        self.told().is_some_and(|o| base(&o).scene.input(&event))
    }
    fn drop_action(&self) -> u32 {
        self.told().map_or(0, |o| base(&o).scene.drop_action())
    }

    fn event(&self, event: WindowEvent) {
        let Some(o) = self.told().filter(|o| !o.is_ending()) else { return };
        let b = base(&o);
        match event {
            WindowEvent::Shown if !b.shown.get() && b.handle.borrow().is_some() => {}
            WindowEvent::Shown => {
                crate::wayland::blur(&o);
                b.mapped.set(true);
                crate::panel::mapping_changed(&o);
                o.set(BACKING, true);
                b.scene.shown();
                present_followers(&o)
            }
            // What was hidden here has told of it, and can show again by now.
            WindowEvent::Hidden if !b.shown.get() => {
                b.mapped.set(false);
                o.set(BACKING, false)
            }
            WindowEvent::Hidden => {}
            WindowEvent::Resized(sz) => {
                b.receiving.set(true);
                b.sized.set(true);
                b.resize(&o, &[(WIDTH, sz.w.into()), (HEIGHT, sz.h.into())]);
                b.size_content(&o);
                b.receiving.set(false);
            }
            WindowEvent::Moved(pos) => {
                b.scene.set_origin(pos);
                o.announce(TRANSFORM)
            }
            WindowEvent::ScaleChanged(scale) => o.set(SCALE, scale),
            WindowEvent::ScreenChanged(id) => {
                b.scene.set_screen(id);
                let screen = id.and_then(|id| crate::screens_with(o.engine(), &[id]).pop());
                tell_screen(&o, screen.into())
            }
            WindowEvent::StateChanged(state) => {
                if let Some(s) = o.state::<Sandboxed>() {
                    s.filled.set(state == WindowState::Maximized);
                    Sandboxed::follow(&o);
                }
                if !o.is_class(&FLOATING) {
                    return b.scene.set_visibility(visibility(state));
                }
                b.receiving.set(true);
                o.set_together(&[
                    (floating::MINIMIZED, (state == WindowState::Minimized).into()),
                    (floating::MAXIMIZED, (state == WindowState::Maximized).into()),
                    (floating::FULLSCREEN, (state == WindowState::Fullscreen).into()),
                ]);
                b.receiving.set(false);
                if !o.is_ending() {
                    update_visibility(&o);
                }
            }
            WindowEvent::ActiveChanged(active) => {
                if active {
                    b.attach_panel();
                } else {
                    crate::panel::keyboard_left(&o);
                }
                b.scene.set_active(active);
                crate::wayland::focus(&o, active)
            }
            WindowEvent::CloseRequested => close_requested(&o),
            WindowEvent::Closed => {
                b.handle.take();
                b.shown.set(false);
                b.mapped.set(false);
                dux_quick::drag::abandoned(&b.scene);
                crate::panel::keyboard_left(&o);
                o.set(BACKING, false);
                present_followers(&o);
                o.emit(LOST, &[])
            }
            WindowEvent::AccessAction { node, action } => dux_quick::access::act(&base(&o).scene, node, &action),
            WindowEvent::DragFinished(action) => dux_quick::drag::finished(&b.scene, action),
        }
    }
    fn accessibility_stopped(&self) {
        if let Some(o) = self.told() {
            dux_quick::access::stop(&base(&o).scene);
        }
    }

    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        self.told().map(|o| dux_quick::access::ask(&base(&o).scene))
    }
}

pub(super) fn close_requested(o: &Obj) {
    if o.is_class(&HOSTED) {
        o.emit(CLOSED, &[]);
        return;
    }
    o.set(VISIBLE, false);
    o.emit(CLOSED, &[])
}

#[test]
fn floating_visibility_follows_the_window_state_after_its_signal() {
    let o = crate::tests::qml(
        r#"FloatingWindow {
            property string log: ""
            onMaximizedChanged: log += "max " + maximized + " "
            onVisibleChanged: function() { log += "visible " + visible + " " + arguments.length + " " }
        }"#,
    );
    let surface = Surface::of(&o);
    let scene = &base(&o).scene;
    let log = o.ty().slot(dux_engine::Atom::new("log")).unwrap();
    let take = || {
        let heard = o.string(log).to_string();
        o.set(log, "");
        heard
    };
    o.set(log, "");
    o.set(floating::MAXIMIZED, true);
    assert_eq!(take(), "max true visible true 0 ");
    assert_eq!(scene.visibility(), 4);
    surface.event(WindowEvent::StateChanged(WindowState::Maximized));
    assert_eq!(take(), "");
    surface.event(WindowEvent::StateChanged(WindowState::Normal));
    assert_eq!(take(), "max false visible true 0 ");
    assert_eq!(scene.visibility(), 2);
    o.set(VISIBLE, false);
    o.set(floating::MAXIMIZED, true);
    assert_eq!(take(), "visible false 0 max true ");
    assert_eq!(scene.visibility(), 0);
    o.set(VISIBLE, true);
    assert_eq!(take(), "visible true 0 ");
    assert_eq!(scene.visibility(), 4);
}

#[test]
fn closing_a_window_releases_its_screen_listener() {
    let o = crate::tests::qml("FloatingWindow {}");
    let (weak, id) = base(&o).screens.borrow().clone().unwrap();
    let global = weak.upgrade().unwrap();
    o.destroy();
    assert!(!global.disconnect(id));
}

#[test]
fn hiding_then_destroying_a_surface_settles_once() {
    let o = crate::tests::qml("FloatingWindow {}");
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    o.engine().provide(Rc::new(super::ShellConfig {
        surface_closed: Some(Rc::new(move || count.set(count.get() + 1))),
        ..Default::default()
    }));
    o.set(BACKING, true);
    o.set(BACKING, false);
    o.destroy();
    assert_eq!(calls.get(), 1);
}

#[test]
fn popup_borrows_keyboard_only_while_grabbing() {
    let win = crate::tests::qml(
        r#"FloatingWindow {
        id: win
        Item { id: below; focus: true; width: 50; height: 50; HoverHandler { id: hover } }
        property string keys: ""
        Shortcut { sequence: "Escape"; onActivated: win.keys += "escape " }
        Shortcut { sequence: "B"; onActivated: win.keys += "parent " }
        PopupWindow {
            id: menu; anchor.window: win
            Shortcut { sequence: "A"; onActivated: win.keys += "popup " }
            Shortcut { sequence: "B"; onActivated: win.keys += "popup " }
            Item { id: above; focus: true; Keys.onPressed: e => win.keys += e.key + " " }
        }
        property var popup: menu
        property bool belowFocused: below.activeFocus
        property bool aboveFocused: above.activeFocus
        property bool hovered: hover.hovered
    }"#,
    );
    let menu = win.get_named("popup").unwrap().as_object().unwrap();
    let check = |below, above| {
        assert_eq!(win.get_named("belowFocused").unwrap().truthy(), below);
        assert_eq!(win.get_named("aboveFocused").unwrap().truthy(), above);
    };
    let parent = Surface::of(&win);
    let child = Surface::of(&menu);
    parent.event(WindowEvent::Shown);
    parent.event(WindowEvent::ActiveChanged(true));
    check(true, false);
    base(&menu).scene.attach();
    child.event(WindowEvent::Shown);
    check(true, false);
    child.event(WindowEvent::Hidden);
    menu.set(popup::GRAB, true);
    let hovered = || win.get_named("hovered").unwrap().truthy();
    let pos = dux_scene::Point::new(10., 10.);
    parent.input(dux_scene::InputEvent::PointerMove { pos, modifiers: Default::default(), time_ms: 0 });
    assert!(hovered());
    child.event(WindowEvent::Shown);
    check(true, true);
    assert!(!hovered());
    child.event(WindowEvent::ActiveChanged(true));
    // Recorded with a grabbing PopupWindow on Qt 6.12.1 under Sway.
    for key in [65, 66, 0x0100_0000, 71] {
        base(&menu).scene.input(&dux_scene::InputEvent::Key(dux_scene::KeyEvent {
            pressed: true,
            key,
            text: String::new(),
            modifiers: dux_scene::Modifiers::NONE,
            repeat: false,
            scan_code: 0,
            plain: 0,
            time_ms: 0,
        }));
    }
    assert_eq!(&*win.get_named("keys").unwrap().text(), "65 parent escape 71 ");
    assert!(base(&win).scene.is_active());
    child.event(WindowEvent::ActiveChanged(false));
    parent.event(WindowEvent::ActiveChanged(false));
    win.engine().poll_events();
    check(false, false);
    parent.event(WindowEvent::ActiveChanged(true));
    check(true, true);
    child.event(WindowEvent::Hidden);
    check(true, false);
    child.event(WindowEvent::Shown);
    check(true, true);
    menu.destroy();
    assert!(win.get_named("belowFocused").unwrap().truthy());
}

#[test]
fn a_panel_waits_for_the_mouse_to_move_once_its_menu_is_gone() {
    // Recorded with a grabbing PopupWindow on Qt 6.12.1 under Sway.
    let kinds = [("FloatingWindow", true), ("PanelWindow", false)];
    // Only Wayland has panels.
    for (kind, at_once) in kinds.into_iter().take(if cfg!(target_os = "linux") { 2 } else { 1 }) {
        let win = crate::tests::qml(&format!(
            "import Quickshell
            {kind} {{
                id: win
                property var popup: menu
                property bool hovered: hover.hovered
                Item {{ width: 50; height: 50; HoverHandler {{ id: hover }} }}
                PopupWindow {{ id: menu; anchor.window: win; grabFocus: true }}
            }}"
        ));
        let menu = win.get_named("popup").unwrap().as_object().unwrap();
        let (parent, child) = (Surface::of(&win), Surface::of(&menu));
        let hovered = || {
            base(&win).scene.frame(Instant::now());
            win.get_named("hovered").unwrap().truthy()
        };
        let to = |x| {
            let pos = dux_scene::Point::new(x, 10.);
            parent.input(dux_scene::InputEvent::PointerMove { pos, modifiers: Default::default(), time_ms: 0 })
        };
        [&win, &menu].iter().for_each(|w| base(w).scene.attach());
        parent.event(WindowEvent::Shown);
        to(10.);
        assert!(hovered());
        child.event(WindowEvent::Shown);
        assert!(!hovered());
        child.event(WindowEvent::Hidden);
        assert_eq!(hovered(), at_once, "{kind}");
        to(11.);
        assert!(hovered());
        child.event(WindowEvent::Shown);
        to(12.);
        child.event(WindowEvent::Hidden);
        assert!(hovered());
    }
}

#[test]
fn who_loses_the_focus_knows_whether_its_window_did() {
    let win = crate::tests::qml(
        r#"FloatingWindow {
        id: win
        property var log: []
        property var popup: menu
        function told() { return log.splice(0).join() }
        Item {
            focus: true
            onActiveFocusChanged: win.log.push((activeFocus ? "in " : "out ") + Window.window.active)
        }
        PopupWindow { id: menu; anchor.window: win }
    }"#,
    );
    let menu = win.get_named("popup").unwrap().as_object().unwrap();
    let (parent, child) = (Surface::of(&win), Surface::of(&menu));
    let told = || {
        win.engine().poll_events();
        win.engine().invoke(&win, "told", &[]).unwrap().unwrap().text().to_string()
    };
    base(&menu).scene.attach();
    parent.event(WindowEvent::Shown);
    child.event(WindowEvent::Shown);
    parent.event(WindowEvent::ActiveChanged(true));
    assert_eq!(told(), "in true");
    // To another program and back.
    parent.event(WindowEvent::ActiveChanged(false));
    assert_eq!(told(), "out false");
    parent.event(WindowEvent::ActiveChanged(true));
    assert_eq!(told(), "in true");
    // To a window that belongs to this one.
    parent.event(WindowEvent::ActiveChanged(false));
    child.event(WindowEvent::ActiveChanged(true));
    assert_eq!(told(), "out true");
    child.event(WindowEvent::ActiveChanged(false));
    parent.event(WindowEvent::ActiveChanged(true));
    assert_eq!(told(), "in true");
    // Away and back at once.
    parent.event(WindowEvent::ActiveChanged(false));
    parent.event(WindowEvent::ActiveChanged(true));
    assert_eq!(told(), "");
}

#[test]
fn fixed_prompt_grows_before_its_maximum_changes() {
    let o = crate::tests::qml(
        r#"FloatingWindow {
        minimumSize: Qt.size(560,245)
        maximumSize: Qt.size(560,220)
    }"#,
    );
    let platform = spec(&o).unwrap();
    assert_eq!(platform.min.h, 245.);
    assert_eq!(platform.max.h, 245.);
    assert_eq!(limit(&o, floating::MAX).h, 220.);
}

#[test]
fn a_key_inserts_rows_before_the_deferred_reveal() {
    // Qt 6.12.1 under Sway: a new row asks to be revealed after a key press.
    let win = crate::tests::qml(
        r#"FloatingWindow {
        id: win
        property int rows: 1
        property int revealed: -1
        property int siblingY: sibling.y
        Column {
            spacing: win.rows
            Item { width: 10; height: 10 }
            Item { id: sibling; width: 10; height: 10 }
        }
        Column {
            focus: true
            Keys.onPressed: win.rows++
            Repeater {
                model: win.rows
                Item {
                    width: 100; height: 24
                    required property int index
                    Component.onCompleted: if (index > 0) Qt.callLater(() => win.revealed = y)
                }
            }
        }
    }"#,
    );
    let surface = Surface::of(&win);
    surface.event(WindowEvent::Shown);
    surface.event(WindowEvent::ActiveChanged(true));
    dux_quick::polish::flush(win.engine());
    surface.input(dux_scene::InputEvent::Key(dux_scene::KeyEvent {
        pressed: true,
        key: 65,
        text: "a".into(),
        modifiers: dux_scene::Modifiers::NONE,
        repeat: false,
        scan_code: 0,
        plain: 0,
        time_ms: 0,
    }));
    assert_eq!(win.get_named("rows").unwrap().number(), 2.);
    // The sibling has no new rows and should still be waiting for the frame.
    assert_eq!(win.get_named("siblingY").unwrap().number(), 11.);
    win.engine().poll_events();
    assert_eq!(win.get_named("revealed").unwrap().number(), 24.);
}

#[test]
fn composing_over_text_can_resize_the_field() {
    let win = crate::tests::qml(
        r#"FloatingWindow {
        id: win
        Item {
            id: root
            width: 400; height: 100
            property alias text: input.text
            readonly property bool composing: input.inputMethodComposing
            TextInput {
                id: input
                focus: true
                text: "hello"
                anchors.left: parent.left
                anchors.right: actions.visible ? actions.left : parent.right
                anchors.rightMargin: actions.visible ? 8 : 16
                Component.onCompleted: selectAll()
            }
            Row {
                id: actions
                anchors.right: parent.right
                visible: root.text.length > 0 || root.composing
                Rectangle { width: 32; height: 32; visible: root.text.length > 0 || root.composing }
            }
        }
        property bool showing: actions.visible
    }"#,
    );
    let surface = Surface::of(&win);
    surface.event(WindowEvent::Shown);
    surface.event(WindowEvent::ActiveChanged(true));
    dux_quick::polish::flush(win.engine());
    assert!(
        surface.input(dux_scene::InputEvent::Ime(dux_scene::ImeEvent::Preedit { text: "に".into(), caret: Some(3) }))
    );
    assert!(win.get_named("showing").unwrap().truthy());
}
