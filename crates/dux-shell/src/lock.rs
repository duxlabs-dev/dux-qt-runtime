// Ported from src/wayland/session_lock.cpp of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::WeakObj;
use dux_quick::{
    access, item,
    scene::{Client, Scene},
};
use dux_scene::{
    AccessTree, Frame, InputEvent, LockEvent, SessionLock, Size, WindowEvent, WindowHandler, WindowRole, WindowSpec,
    WindowState,
};
use std::time::Instant;
use window::{content_data, surface_closed};

pub(super) fn register(e: &Engine) {
    e.register("Quickshell.Wayland", &[], &[("WlSessionLock", &LOCK), ("WlSessionLockSurface", &SURFACE)]);
}
class! {
    pub(super) LOCK "WlSessionLock": RELOADABLE, mod lock {
        qt: "WlSessionLock";
        state: |_| Rc::new(Lock::default());
        default: "surface";
        props {
            LOCKED "locked": Ty::Bool;
            SECURE "secure": Ty::Bool, flag::READONLY;
            SURFACE "surface": Ty::Component;
        }
        signals {
            LOCK_STATE "lockStateChanged";
            SECURE_STATE "secureStateChanged";
            COMPONENT "surfaceComponentChanged";
        }
    }
}
/// The session's lock. A reloaded config takes it over from the one before.
struct Held {
    lock: Rc<dyn SessionLock>,
    owner: Rc<RefCell<WeakObj>>,
}
#[derive(Default)]
struct Lock {
    /// The config is loaded. Before that nothing locks, as the lock of the one before may still come.
    ready: Cell<bool>,
    wanted: Cell<bool>,
    busy: Cell<bool>,
    again: Cell<bool>,
    telling: Cell<bool>,
    held: RefCell<Option<Held>>,
}
fn state(o: &Obj) -> &Lock {
    o.state().unwrap()
}
impl Native for Lock {
    fn begin(&self, o: &Obj) {
        on_screens(o, |o| {
            let l = state(o);
            if l.held.borrow().is_none() || l.busy.get() {
                return;
            }
            // Qt unlocks when a new screen gets no surface. The compositor keeps such a screen blank.
            if let Err(why) = cover(o) {
                o.warn(&why)
            }
            show(o)
        });
    }
    fn complete(&self, o: &Obj) {
        reload::enrol(o)
    }
    /// `locked` tells whether there is a lock, which a write only asks for.
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        match slot {
            lock::LOCKED if !self.telling.get() => {
                if self.wanted.replace(v.truthy()) != v.truthy() {
                    realize(o)
                }
                None
            }
            lock::SURFACE if self.held.borrow().is_some() => {
                o.warn("WlSessionLock.surfaceComponent cannot be changed while the lock is active.");
                None
            }
            _ => Some(v),
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            lock::LOCKED => o.emit(lock::LOCK_STATE, &[]),
            lock::SECURE => o.emit(lock::SECURE_STATE, &[]),
            lock::SURFACE => o.emit(lock::COMPONENT, &[]),
            _ => {}
        }
    }
    fn leaving(&self, o: &Obj) {
        if self.held.take().is_some() {
            o.warn(
                "Session lock object was destroyed without unlocking. The session will stay locked in case this was \
                 accidental.",
            )
        }
    }
}
pub(super) fn reload(o: &Obj, old: Option<&Obj>) {
    let l = state(o);
    if l.ready.replace(true) {
        return;
    }
    if let Some(old) = old.filter(|old| old.is_class(&LOCK))
        && let Some(held) = state(old).held.take()
    {
        // A screen takes only one surface at a time.
        panes(old).iter().for_each(close);
        held.owner.replace(o.downgrade());
        l.held.replace(Some(held));
        tell(o, old.flag(lock::SECURE));
    }
    realize(o)
}
fn tell(o: &Obj, secure: bool) {
    let l = state(o);
    let locked = l.held.borrow().is_some();
    if !locked {
        o.set(lock::SECURE, false)
    }
    l.telling.set(true);
    o.set(lock::LOCKED, locked);
    l.telling.set(false);
    o.set(lock::SECURE, secure)
}
fn realize(o: &Obj) {
    let l = state(o);
    if l.busy.get() || !l.ready.get() {
        l.again.set(true);
        return;
    }
    loop {
        l.again.set(false);
        l.busy.set(true);
        let refused = if l.wanted.get() { start(o).err() } else { None };
        if let Some(why) = &refused {
            o.warn(why)
        }
        // What is locked already stays so, whatever is wrong with a reloaded config.
        let refused = refused.is_some() && l.held.borrow().is_none();
        if !l.wanted.get() || refused {
            release(o)
        }
        l.busy.set(false);
        if refused {
            let weak = o.downgrade();
            o.engine().later(move || {
                if let Some(o) = weak.upgrade() {
                    o.announce(lock::LOCKED);
                    o.emit(lock::LOCK_STATE, &[])
                }
            })
        }
        if !l.again.get() {
            return;
        }
    }
}
fn start(o: &Obj) -> Result<(), String> {
    let l = state(o);
    let desktop = compositor(o).ok_or("Cannot start session lock: there is no compositor that supports it.")?;
    // The surfaces are made before the session locks, so that the screens are blank for as short as can be.
    let covered = cover(o);
    if l.held.borrow().is_none() {
        covered.clone()?;
        let owner = Rc::new(RefCell::new(o.downgrade()));
        let to = owner.clone();
        let heard = Rc::new(move |event| {
            let o = to.borrow().upgrade();
            let Some(o) = o.filter(|o| !o.is_ending() && state(o).held.borrow().is_some()) else { return };
            match event {
                LockEvent::Locked => o.set(lock::SECURE, true),
                LockEvent::Finished => release(&o),
            }
        });
        let lock = desktop.lock(heard).map_err(|why| format!("Failed to acquire session lock: {why}."))?;
        l.held.replace(Some(Held { lock, owner }));
    }
    show(o);
    tell(o, o.flag(lock::SECURE));
    covered
}
fn release(o: &Obj) {
    let l = state(o);
    l.wanted.set(false);
    let held = l.held.take();
    if let Some(held) = held {
        held.lock.unlock()
    }
    panes(o).iter().for_each(Obj::retire);
    tell(o, false)
}
fn panes(o: &Obj) -> Vec<Obj> {
    o.owned_children().into_iter().filter(|p| p.is_class(&SURFACE) && !p.is_ending()).collect()
}
/// Gives each screen its surface.
fn cover(o: &Obj) -> Result<(), String> {
    let component = o.obj(lock::SURFACE).ok_or("WlSessionLock.surface is null.")?;
    let screens = screens(o.engine());
    let mut old = panes(o);
    old.retain(|p| {
        let stays = screens.iter().any(|s| screen_id(s) == Some(pane(p).screen.get()));
        if !stays {
            p.retire()
        }
        stays
    });
    let mut failed = Ok(());
    for screen in &screens {
        let Some(id) = screen_id(screen) else { continue };
        if old.iter().any(|p| pane(p).screen.get() == id) {
            continue;
        }
        let made = dux_engine::builtin::make(&component, None, |p| {
            if p.is_class(&SURFACE) {
                p.set_parent(Some(o));
                place(p, screen, id)
            }
        })
        .map_err(|e| e.to_string());
        match made {
            Ok(made) if made.is_class(&SURFACE) => {}
            Ok(made) => {
                made.destroy_later();
                failed = Err("WlSessionLock.surface does not create a WlSessionLockSurface.".into());
            }
            Err(why) => failed = Err(why),
        }
    }
    failed
}

class! {
    pub(super) SURFACE "WlSessionLockSurface": RELOADABLE, mod surface {
        qt: "WlSessionLockSurface";
        state: |o| Rc::new(Pane::new(o));
        default: "data";
        props {
            CONTENT "contentItem": Ty::Object("Item"), flag::READONLY | flag::CONSTANT;
            VISIBLE "visible": Ty::Bool, flag::READONLY;
            WIDTH "width": Ty::Int, flag::READONLY;
            HEIGHT "height": Ty::Int, flag::READONLY;
            SCREEN "screen": Ty::Object("ShellScreen"), flag::READONLY;
            COLOR "color": Ty::Color => Def::Color(1., 1., 1., 1.);
            DATA "data": Ty::List(""), flag::COMPUTED;
        }
    }
}
struct Pane {
    scene: Scene,
    screen: Cell<u64>,
    window: RefCell<Option<Rc<dyn dux_scene::Window>>>,
}
fn pane(o: &Obj) -> &Pane {
    o.state().unwrap()
}
impl Pane {
    fn new(o: &Obj) -> Self {
        let scene = Scene::detached(o.engine(), &dux_quick::scene::ROOT_ITEM);
        scene.set_client(Rc::new(Glass(o.downgrade())));
        Self { scene, screen: Cell::new(0), window: RefCell::default() }
    }
}
impl Native for Pane {
    fn begin(&self, o: &Obj) {
        self.scene.set_owner(o);
        self.scene.set_color(o.get(surface::COLOR).as_color().unwrap());
        let content = self.scene.content().clone();
        o.own(content.clone());
        o.set_quiet(surface::CONTENT, content)
    }
    fn append(&self, o: &Obj, s: Slot, c: &Obj) -> bool {
        if s == surface::DATA
            && let Some(item) = o.obj(surface::CONTENT)
        {
            dux_engine::create::append(&item, item::item::DATA, c);
        }
        s == surface::DATA
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == surface::DATA { content_data(o, surface::CONTENT) } else { Value::Undefined }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == surface::COLOR {
            self.scene.set_color(o.get(s).as_color().unwrap())
        }
    }
    fn leaving(&self, o: &Obj) {
        close(o)
    }
}
fn close(o: &Obj) {
    let window = pane(o).window.take();
    if let Some(w) = window {
        w.close();
        // What it drew with stays until then.
        surface_closed(o)
    }
}
/// The compositor gives the surface its screen's size, so it is laid out for that from the start.
fn place(o: &Obj, screen: &Obj, id: u64) {
    pane(o).screen.set(id);
    pane(o).scene.set_screen(Some(id));
    if let Some(platform) = &config(o).platform {
        pane(o).scene.set_scale(platform.window_scale(Some(id)));
    }
    o.set(surface::SCREEN, screen.clone());
    resize(o, Size::new(screen.num(screen::W), screen.num(screen::H)))
}
fn resize(o: &Obj, size: Size) {
    pane(o).scene.set_size(size);
    o.set_together(&[(surface::WIDTH, size.w.into()), (surface::HEIGHT, size.h.into())])
}
fn show(o: &Obj) {
    for p in panes(o) {
        let state = pane(&p);
        let Some(platform) = config(o).platform.clone().filter(|_| state.window.borrow().is_none()) else { continue };
        let spec = WindowSpec {
            role: WindowRole::Lock { screen: state.screen.get() },
            app_id: config(o).app_id.clone(),
            title: String::new(),
            size: state.scene.size(),
            min: Size::default(),
            max: Size::new(f64::INFINITY, f64::INFINITY),
            screen: Some(state.screen.get()),
            flags: 0,
            decorations: false,
            own_frame: false,
            // Where a frame isn't opaque, the compositor's own background shows.
            transparent: p.get(surface::COLOR).as_color().is_none_or(|c| c.a < 1.),
            state: WindowState::Normal,
        };
        state.scene.attach();
        match platform.open(spec, Rc::new(Glass(p.downgrade()))) {
            Ok(w) => {
                state.scene.set_visibility(2);
                state.scene.set_scale(w.scale());
                state.window.replace(Some(w.clone()));
                w.show();
                w.request_frame()
            }
            Err(why) => o.warn(&format!("Cannot show a lock surface: {why}")),
        }
    }
}
struct Glass(WeakObj);
impl Glass {
    fn pane(&self) -> Option<Obj> {
        self.0.upgrade().filter(|o| !o.is_ending())
    }
}
impl Client for Glass {
    fn window(&self) -> Option<Rc<dyn dux_scene::Window>> {
        pane(&self.0.upgrade()?).window.borrow().clone()
    }
}
impl WindowHandler for Glass {
    fn frame(&self, now: Instant) -> Option<Frame> {
        pane(&self.pane()?).scene.frame(now)
    }
    fn input(&self, event: InputEvent) -> bool {
        self.pane().is_some_and(|o| pane(&o).scene.input(&event))
    }
    fn drop_action(&self) -> u32 {
        self.pane().map_or(0, |o| pane(&o).scene.drop_action())
    }

    fn event(&self, event: WindowEvent) {
        let Some(o) = self.pane() else { return };
        let scene = &pane(&o).scene;
        match event {
            WindowEvent::Shown => o.set(surface::VISIBLE, true),
            WindowEvent::Hidden => o.set(surface::VISIBLE, false),
            WindowEvent::Resized(size) => resize(&o, size),
            WindowEvent::Moved(at) => scene.set_origin(at),
            WindowEvent::ScaleChanged(scale) => scene.set_scale(scale),
            WindowEvent::ActiveChanged(active) => scene.set_active(active),
            WindowEvent::AccessAction { node, action } => access::act(scene, node, &action),
            WindowEvent::Closed => {
                pane(&o).window.take();
                o.set(surface::VISIBLE, false)
            }
            WindowEvent::DragFinished(action) => dux_quick::drag::finished(scene, action),
            WindowEvent::ScreenChanged(_) | WindowEvent::StateChanged(_) | WindowEvent::CloseRequested => {}
        }
    }
    fn accessibility_stopped(&self) {
        if let Some(o) = self.pane() {
            access::stop(&pane(&o).scene);
        }
    }

    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        self.pane().map(|o| access::ask(&pane(&o).scene))
    }
}
