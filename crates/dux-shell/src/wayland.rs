// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{SigId, WeakObj};
use dux_scene::{Hold, Rect, Toplevel, ToplevelEvent, ToplevelList, ToplevelRequest};
use services::{Together, append, child, model, remove, rows};
use std::collections::VecDeque;
use window::{WINDOW, floating, handle, window as base};

pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Wayland",
        &[],
        &[("BackgroundEffect", &EFFECT), ("Toplevel", &TOP), ("ToplevelManager", &MANAGER)],
    );
}
class! {
    EFFECT "BackgroundEffect", mod effect {
        qt: "qs::wayland::background_effect::BackgroundEffect";
        kind: Kind::Abstract("attached to a window");
        attached: BACKGROUND;
    }
}
class! {
    BACKGROUND "BackgroundEffectAttached", mod background {
        state: |_| Rc::new(Blur::default());
        props {
            REGION "blurRegion": Ty::Object("Region");
        }
    }
}
#[derive(Default)]
struct Blur(RefCell<Option<(WeakObj, u64)>>);
impl Native for Blur {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some((w, id)) = self.0.take() {
            w.disconnect(id);
        }
        if let Some(r) = o.obj(background::REGION) {
            let w = o.downgrade();
            let id = r.on(geometry::region::CHANGED, move |_, _| {
                if let Some(o) = w.upgrade()
                    && let Some(p) = o.parent()
                {
                    blur(&p)
                }
            });
            self.0.replace(Some((r.downgrade(), id)));
        }
        if let Some(p) = o.parent() {
            blur(&p)
        }
    }
}
pub fn blur(o: &Obj) {
    if let Some(w) = handle(o) {
        let region = o.attached_if(&BACKGROUND).and_then(|a| a.obj(background::REGION));
        w.set_blur_region(region.as_ref().map(crate::region::rectangles));
    }
}
class! {
    MANAGER "ToplevelManager", mod manager {
        qt: "qs::wayland::toplevel::ToplevelManagerQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Manager::default());
        props {
            MODEL "toplevels": Ty::Object("ObjectModel"), flag::CONSTANT | flag::READONLY;
            ACTIVE "activeToplevel": Ty::Object("Toplevel"), flag::READONLY;
        }
    }
}
/// Holds on to the compositor's list of every program's windows. Without one, the shell's own are listed.
#[derive(Default)]
struct Manager {
    foreign: RefCell<Option<Hold>>,
    /// The row of one of our own windows that is just being added or removed.
    moving: RefCell<Option<Obj>>,
    /// What handlers of that did to our own windows, which has to wait until the list has changed.
    waiting: RefCell<VecDeque<Waiting>>,
}
enum Waiting {
    Window(WeakObj),
    /// The row of a window that is gone by then.
    Row(Obj),
}
impl Native for Manager {
    fn begin(&self, o: &Obj) {
        model(o, manager::MODEL);
        let Some(desktop) = compositor(o) else { return };
        let weak = o.downgrade();
        let heard = Rc::new(move |event| {
            if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                heard(&o, event)
            }
        });
        let Some(hold) = desktop.watch_toplevels(ToplevelList::Managed, heard) else { return };
        self.foreign.replace(Some(hold));
        on_screens(o, place)
    }
}
/// The manager, unless the compositor fills its list.
fn own(e: &Engine) -> Option<Obj> {
    let m = e.singleton(&e.native_type(&MANAGER)).ok()?;
    let foreign = m.state::<Manager>()?.foreign.borrow().is_some();
    (!foreign).then_some(m)
}
pub(super) fn foreign_id(t: &Obj) -> Option<u64> {
    t.state::<Top>()?.id.get()
}
fn heard(m: &Obj, event: ToplevelEvent) {
    let all = rows(m, manager::MODEL);
    let find = |id| all.iter().find(|t| foreign_id(t) == Some(id)).cloned();
    match event {
        ToplevelEvent::Changed(new) => {
            let known = find(new.id);
            let t = known.clone().unwrap_or_else(|| child(m, &TOP));
            t.state::<Top>().unwrap().id.set(Some(new.id));
            let parent = new.parent.and_then(find);
            let (active, address) = (new.activated, new.address);
            // Output and title updates can still carry the old activation while
            // another handle has already reported focus.
            let activation_changed = active != t.flag(top::ACTIVE);
            describe(&t, new, parent);
            if activation_changed && active {
                m.set(manager::ACTIVE, t.clone())
            } else if activation_changed && m.obj(manager::ACTIVE).as_ref() == Some(&t) {
                m.set(manager::ACTIVE, Value::Null)
            }
            if known.is_none() {
                append(m, manager::MODEL, &t)
            }
            if t.state::<Top>().unwrap().address.replace(address) != address
                && let Some(address) = address
            {
                services::hyprland::map_toplevel(&t, address)
            }
        }
        ToplevelEvent::Closed(id) => {
            let Some(t) = find(id) else { return };
            t.emit(top::CLOSED, &[]);
            if m.obj(manager::ACTIVE).as_ref() == Some(&t) {
                m.set(manager::ACTIVE, Value::Null)
            }
            remove(m, manager::MODEL, &t);
            t.destroy_later()
        }
    }
}
fn describe(t: &Obj, new: Toplevel, parent: Option<Obj>) {
    let mut all = Together::default();
    all.set(t, top::APP, new.app_id);
    all.set(t, top::TITLE, new.title);
    all.set(t, top::PARENT, parent);
    all.set(t, top::MAX, new.maximized);
    all.set(t, top::MIN, new.minimized);
    all.set(t, top::FULL, new.fullscreen);
    all.set(t, top::ACTIVE, new.activated);
    all.list(t, top::SCREENS, screens_with(t.engine(), &new.screens).into_iter().map(Value::from).collect());
    t.state::<Top>().unwrap().screens.replace(new.screens);
    all.tell()
}
/// A window can enter a screen before that is announced.
fn place(m: &Obj) {
    let mut all = Together::default();
    for t in rows(m, manager::MODEL) {
        let screens = screens_with(t.engine(), &t.state::<Top>().unwrap().screens.borrow());
        all.list(&t, top::SCREENS, screens.into_iter().map(Value::from).collect())
    }
    all.tell()
}
class! {
    pub(super) TOP "Toplevel", mod top {
        qt: "qs::wayland::toplevel::Toplevel";
        kind: Kind::Abstract("use ToplevelManager");
        state: |_| Rc::new(Top::default());
        props {
            APP "appId": Ty::String, flag::READONLY;
            TITLE "title": Ty::String, flag::READONLY;
            PARENT "parent": Ty::Object("Toplevel"), flag::READONLY;
            ACTIVE "activated": Ty::Bool, flag::READONLY;
            SCREENS "screens": Ty::Array, flag::READONLY;
            MAX "maximized": Ty::Bool;
            MIN "minimized": Ty::Bool;
            FULL "fullscreen": Ty::Bool;
        }
        signals {
            CLOSED "closed";
        }
        methods {
            "activate" => activate;
            "close" => close;
            "fullscreenOn" => fullscreen;
            "setRectangle" => |t, a| {
                let rect = match a.get(1) {
                    Some(Value::Rect(r)) => **r,
                    _ => Rect::default(),
                };
                Ok(stand_in(t, arg(a, 0).as_object(), rect))
            };
            "unsetRectangle" => |t, _| Ok(stand_in(t, None, Rect::default()));
        }
    }
}
pub(super) const GONE: SigId = top::CLOSED;
#[derive(Default)]
struct Top {
    /// The window, if it is one of the shell's own.
    window: RefCell<WeakObj>,
    /// The compositor's.
    id: Cell<Option<u64>>,
    screens: RefCell<Vec<u64>>,
    /// Hyprland's number for it.
    address: Cell<Option<u64>>,
    /// The panel that shows it, and what tells of a new surface of that.
    shown_in: RefCell<Option<(WeakObj, u64)>>,
}
fn owner(t: &Obj) -> Option<Obj> {
    t.state::<Top>()?.window.borrow().upgrade()
}
fn ask(t: &Obj, what: ToplevelRequest<'_>) -> bool {
    let Some(id) = foreign_id(t) else { return false };
    if let Some(desktop) = compositor(t) {
        desktop.ask_toplevel(id, what)
    }
    true
}
impl Native for Top {
    /// The compositor decides, and tells when it did.
    fn filter(&self, t: &Obj, s: Slot, v: Value) -> Option<Value> {
        let what = match s {
            top::MAX => ToplevelRequest::Maximize(v.truthy()),
            top::MIN => ToplevelRequest::Minimize(v.truthy()),
            top::FULL => ToplevelRequest::Fullscreen(v.truthy(), None),
            _ => return Some(v),
        };
        (!ask(t, what)).then_some(v)
    }
    fn changed(&self, t: &Obj, s: Slot, _: &Value) {
        let Some(o) = owner(t) else { return };
        match s {
            top::MAX => o.set(floating::MAXIMIZED, t.flag(s)),
            top::MIN => o.set(floating::MINIMIZED, t.flag(s)),
            top::FULL => o.set(floating::FULLSCREEN, t.flag(s)),
            _ => {}
        }
    }
    fn leaving(&self, _: &Obj) {
        self.let_go();
    }
}
impl Top {
    fn let_go(&self) -> Option<Obj> {
        let (window, id) = self.shown_in.take()?;
        let window = window.upgrade()?;
        window.disconnect(id);
        Some(window)
    }
}
fn stand_in(t: &Obj, window: Option<Obj>, rect: Rect) -> Value {
    let top = t.state::<Top>().unwrap();
    let before = top.let_go();
    let window = window.filter(|w| w.is_class(&WINDOW));
    if let Some(old) = before.filter(|old| Some(old) != window.as_ref()).as_ref().and_then(handle) {
        ask(t, ToplevelRequest::Rectangle(&*old, None));
    }
    let Some(window) = window else { return Value::Undefined };
    let show = move |t: &Obj, window: &Obj| {
        if let Some(w) = handle(window) {
            ask(t, ToplevelRequest::Rectangle(&*w, Some(rect)));
        }
    };
    show(t, &window);
    let weak = t.downgrade();
    let id = window.on(base::CONNECTED, move |window, _| {
        if let Some(t) = weak.upgrade() {
            show(&t, window)
        }
    });
    top.shown_in.replace(Some((window.downgrade(), id)));
    Value::Undefined
}
fn activate(t: &Obj, _: &[Value]) -> Result<Value, Error> {
    ask(t, ToplevelRequest::Activate);
    if let Some(o) = owner(t) {
        o.set(floating::MINIMIZED, false);
        if let Some(w) = handle(&o) {
            w.activate()
        }
    }
    Ok(Value::Undefined)
}
fn close(t: &Obj, _: &[Value]) -> Result<Value, Error> {
    ask(t, ToplevelRequest::Close);
    if let Some(o) = owner(t) {
        // A close request goes through QsWindow so an onClosed handler
        // can show the window again. Window::close destroys the surface.
        super::window::close_requested(&o)
    }
    Ok(Value::Undefined)
}
fn fullscreen(t: &Obj, a: &[Value]) -> Result<Value, Error> {
    ask(t, ToplevelRequest::Fullscreen(true, arg(a, 0).as_object().as_ref().and_then(screen_id)));
    if let Some(o) = owner(t) {
        if let Some(s) = arg(a, 0).as_object() {
            o.set(base::SCREEN, s)
        }
        o.set(floating::FULLSCREEN, true)
    }
    Ok(Value::Undefined)
}
/// The row of one of our own windows.
fn row_of(manager: &Obj, window: &Obj) -> Option<Obj> {
    rows(manager, manager::MODEL).into_iter().find(|t| owner(t).as_ref() == Some(window))
}
/// Lists one of our own windows as it is now.
pub fn sync(o: &Obj) {
    let Some(manager) = own(o.engine()) else { return };
    let state = manager.state::<Manager>().unwrap();
    if state.moving.borrow().is_some() {
        state.waiting.borrow_mut().push_back(Waiting::Window(o.downgrade()));
        return;
    }
    match (o.flag(base::VISIBLE), row_of(&manager, o)) {
        (true, known) => show(&manager, o, known),
        (false, Some(t)) => hide(&manager, &t),
        (false, None) => {}
    }
    catch_up(&manager)
}
/// One of our own windows is being destroyed.
pub fn forget(o: &Obj) {
    let Some(manager) = own(o.engine()) else { return };
    let state = manager.state::<Manager>().unwrap();
    let moving = state.moving.borrow().clone();
    let is_moving = moving.is_some();
    let Some(t) = moving.filter(|t| owner(t).as_ref() == Some(o)).or_else(|| row_of(&manager, o)) else { return };
    if is_moving {
        state.waiting.borrow_mut().push_back(Waiting::Row(t));
        return;
    }
    hide(&manager, &t);
    catch_up(&manager)
}
fn catch_up(manager: &Obj) {
    let state = manager.state::<Manager>().unwrap();
    loop {
        let next = state.waiting.borrow_mut().pop_front();
        match next {
            Some(Waiting::Window(o)) => {
                if let Some(o) = o.upgrade().filter(|o| !o.is_ending()) {
                    sync(&o)
                }
            }
            Some(Waiting::Row(t)) => {
                if rows(manager, manager::MODEL).contains(&t) {
                    hide(manager, &t)
                }
            }
            None => return,
        }
    }
}
fn change_list(manager: &Obj, t: &Obj, change: fn(&Obj, Slot, &Obj)) {
    let state = manager.state::<Manager>().unwrap();
    state.moving.replace(Some(t.clone()));
    change(manager, manager::MODEL, t);
    state.moving.take();
}
fn hide(manager: &Obj, t: &Obj) {
    if t.flag(top::ACTIVE) {
        manager.set(manager::ACTIVE, Value::Null)
    }
    change_list(manager, t, remove);
    t.emit(top::CLOSED, &[]);
    t.destroy_later()
}
fn show(manager: &Obj, o: &Obj, known: Option<Obj>) {
    let is_new = known.is_none();
    let t = known.unwrap_or_else(|| {
        let t = child(manager, &TOP);
        t.state::<Top>().unwrap().window.replace(o.downgrade());
        t
    });
    let mut app = o.string(floating::APP);
    if app.is_empty() {
        app = Rc::from(config(o).app_id.as_str())
    }
    let parent = o.obj(floating::PARENT).and_then(|p| row_of(manager, &p));
    let screens = o.obj(base::SCREEN).into_iter().map(Value::from).collect::<Vec<_>>();
    t.set_together(&[
        (top::APP, app.into()),
        (top::TITLE, o.get(floating::TITLE)),
        (top::PARENT, parent.into()),
        (top::SCREENS, screens.into()),
        (top::MAX, o.get(floating::MAXIMIZED)),
        (top::MIN, o.get(floating::MINIMIZED)),
        (top::FULL, o.get(floating::FULLSCREEN)),
    ]);
    if is_new {
        change_list(manager, &t, append)
    }
}

pub fn focus(o: &Obj, active: bool) {
    let Some(m) = own(o.engine()) else { return };
    let Some(t) = row_of(&m, o) else { return };
    if active {
        if let Some(prev) = m.obj(manager::ACTIVE)
            && prev != t
        {
            prev.set(top::ACTIVE, false)
        }
        m.set(manager::ACTIVE, t.clone())
    } else if m.obj(manager::ACTIVE).as_ref() == Some(&t) {
        m.set(manager::ACTIVE, Value::Null)
    }
    t.set(top::ACTIVE, active)
}
