// Ported from src/wayland of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{SigId, WeakObj};
use dux_quick::{
    item,
    scene::{self, SceneChange, WeakScene},
};
use dux_scene::{
    Affine, Capture, CaptureEvent, CaptureSource, Cmd, Color, Desktop, DisplayList, Hold, ImageCmd, Rect, Sampling,
    Size, TextureSource, ToplevelEvent, ToplevelList, Turn, Window,
};
use services::{Together, append, child, model, remove, rows};
use std::time::Duration;
use window::{WINDOW, handle, window as base};

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Wayland",
        &[],
        &[
            ("IdleInhibitor", &IDLE_INHIBITOR),
            ("IdleMonitor", &IDLE_MONITOR),
            ("ShortcutInhibitor", &SHORTCUT_INHIBITOR),
            ("Screencopy", &CAPABILITIES),
            ("ExtToplevelList", &EXT_LIST),
            ("ExtToplevel", &EXT_TOPLEVEL),
            ("ScreencopyView", &SCREENCOPY),
        ],
    );
}
class! {
    IDLE_INHIBITOR "IdleInhibitor": dux_engine::builtin::QT_OBJECT, mod idle_inhibitor {
        qt: "qs::wayland::idle_inhibit::IdleInhibitor";
        state: |_| Rc::new(Inhibitor::new(&IDLE));
        props {
            ENABLED "enabled": Ty::Bool;
            WINDOW "window": Ty::Object("");
        }
    }
}
/// What an inhibitor does for its window.
struct Wish {
    enabled: Slot,
    window: Slot,
    ask: fn(&Obj, &dyn Desktop, &dyn Window) -> Option<Hold>,
    active: Option<Slot>,
    missing: &'static str,
}
static IDLE: Wish = Wish {
    enabled: idle_inhibitor::ENABLED,
    window: idle_inhibitor::WINDOW,
    ask: |_, desktop, window| desktop.inhibit_idle(window),
    active: None,
    missing: "Cannot enable idle inhibitor as idle-inhibit-unstable-v1 is not supported by the current compositor.",
};
static SHORTCUTS: Wish = Wish {
    enabled: shortcut_inhibitor::ENABLED,
    window: shortcut_inhibitor::WINDOW,
    ask: |o, desktop, window| {
        let weak = o.downgrade();
        desktop.inhibit_shortcuts(
            window,
            Rc::new(move |on| {
                if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                    granted(&o, on)
                }
            }),
        )
    },
    active: Some(shortcut_inhibitor::ACTIVE),
    missing: "Cannot enable shortcuts inhibitor as keyboard-shortcuts-inhibit-unstable-v1 is not supported by the \
              current compositor.",
};
/// Its window, as long as that can come, go and get the keyboard.
struct Followed {
    window: WeakObj,
    backing: u64,
    scene: WeakScene,
    active: u64,
}
impl Followed {
    fn new(o: &Obj, window: &Obj) -> Option<Self> {
        let scene = scene::owned_by(window)?;
        let update = |o: &WeakObj| {
            if let Some(o) = o.upgrade().filter(|o| !o.is_ending()) {
                o.state::<Inhibitor>().unwrap().update(&o)
            }
        };
        let (shown, active) = (o.downgrade(), o.downgrade());
        let backing = window.on(SigId::changed(base::BACKING), move |_, _| update(&shown));
        let watch = scene.watch(move |_, change| {
            if matches!(change, SceneChange::Active) {
                update(&active)
            }
        });
        Some(Self { window: window.downgrade(), backing, scene: scene.downgrade(), active: watch })
    }
}
impl Drop for Followed {
    fn drop(&mut self) {
        if let Some(w) = self.window.upgrade() {
            w.disconnect(self.backing);
        }
        if let Some(s) = self.scene.upgrade() {
            s.unwatch(self.active)
        }
    }
}
struct Inhibitor {
    wish: &'static Wish,
    followed: RefCell<Option<Followed>>,
    /// For the window with this id. One that the compositor cannot give isn't asked for again.
    held: RefCell<Option<(u64, Option<Hold>)>>,
    granted: Cell<bool>,
}
impl Inhibitor {
    fn new(wish: &'static Wish) -> Self {
        Self { wish, followed: RefCell::default(), held: RefCell::default(), granted: Cell::new(false) }
    }
    fn update(&self, o: &Obj) {
        let window = o.obj(self.wish.window).filter(|w| o.flag(self.wish.enabled) && w.flag(base::BACKING));
        let on = window.as_ref().and_then(handle);
        let id = on.as_ref().map(|w| w.id());
        if self.held.borrow().as_ref().map(|held| held.0) != id {
            self.held.take();
            self.granted.set(false);
            if let Some(w) = on {
                let hold = compositor(o).and_then(|desktop| (self.wish.ask)(o, &*desktop, &*w));
                if hold.is_none() {
                    o.warn(self.wish.missing)
                }
                self.held.replace(Some((w.id(), hold)));
            }
        }
        if let Some(slot) = self.wish.active {
            let focused = window.and_then(|w| scene::owned_by(&w)).is_some_and(|s| s.is_active());
            o.set(slot, self.granted.get() && focused)
        }
    }
}
impl Native for Inhibitor {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        let other = s == self.wish.window && !v.as_object().is_some_and(|w| w.is_class(&WINDOW));
        Some(if other { Value::Null } else { v })
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == self.wish.window {
            let followed = o.obj(s).and_then(|w| Followed::new(o, &w));
            self.followed.replace(followed);
        }
        if s == self.wish.window || s == self.wish.enabled {
            self.update(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.followed.take();
        self.held.take();
    }
}
fn granted(o: &Obj, on: bool) {
    let i = o.state::<Inhibitor>().unwrap();
    i.granted.set(on);
    i.update(o);
    // A window that goes takes it along. Otherwise the user took it back, and code has to ask again.
    if !on && o.obj(i.wish.window).is_some_and(|w| w.flag(base::VISIBLE)) {
        o.set(i.wish.enabled, false);
        o.emit(shortcut_inhibitor::CANCELLED, &[])
    }
}
class! {
    IDLE_MONITOR "IdleMonitor": dux_engine::builtin::QT_OBJECT, mod idle_monitor {
        qt: "qs::wayland::idle_notify::IdleMonitor";
        state: |_| Rc::new(Monitor::default());
        props {
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            TIMEOUT "timeout": Ty::Real;
            RESPECT "respectInhibitors": Ty::Bool => Def::Bool(true);
            IDLE "isIdle": Ty::Bool, flag::READONLY;
        }
    }
}
#[derive(Default)]
struct Monitor(RefCell<Option<Hold>>);
impl Native for Monitor {
    fn complete(&self, o: &Obj) {
        reload::after(o, watch_idle)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s != idle_monitor::IDLE && o.is_complete() && reload::ready(o) {
            watch_idle(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.0.take();
    }
}
fn watch_idle(o: &Obj) {
    let monitor = o.state::<Monitor>().unwrap();
    monitor.0.take();
    o.set(idle_monitor::IDLE, false);
    if !o.flag(idle_monitor::ENABLED) || config(o).platform.is_none() {
        return;
    }
    let after = Duration::try_from_secs_f64(o.num(idle_monitor::TIMEOUT).max(0.)).unwrap_or(Duration::MAX);
    let weak = o.downgrade();
    let heard = Rc::new(move |idle: bool| {
        if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
            o.set(idle_monitor::IDLE, idle)
        }
    });
    let hold = compositor(o).and_then(|desktop| desktop.watch_idle(after, o.flag(idle_monitor::RESPECT), heard));
    if hold.is_none() {
        o.warn("Cannot create idle monitor as ext-idle-notify-v1 is not supported by the current compositor.")
    }
    monitor.0.replace(hold);
}
class! {
    SHORTCUT_INHIBITOR "ShortcutInhibitor": dux_engine::builtin::QT_OBJECT, mod shortcut_inhibitor {
        qt: "qs::wayland::shortcuts_inhibit::ShortcutInhibitor";
        state: |_| Rc::new(Inhibitor::new(&SHORTCUTS));
        props {
            ENABLED "enabled": Ty::Bool;
            WINDOW "window": Ty::Object("");
            ACTIVE "active": Ty::Bool, flag::READONLY;
        }
        signals {
            CANCELLED "cancelled";
        }
    }
}
class! {
    CAPABILITIES "Screencopy", mod capabilities {
        qt: "qs::wayland::screencopy::ScreencopyQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Capabilities);
        props {
            TOPLEVELS "canCaptureToplevels": Ty::Bool, flag::CONSTANT | flag::READONLY;
            EXT "canCaptureExtToplevels": Ty::Bool, flag::CONSTANT | flag::READONLY;
        }
    }
}
struct Capabilities;
impl Native for Capabilities {
    fn begin(&self, o: &Obj) {
        let can = |list| compositor(o).is_some_and(|desktop| desktop.can_capture(list));
        o.set(capabilities::TOPLEVELS, can(ToplevelList::Managed));
        o.set(capabilities::EXT, can(ToplevelList::Listed))
    }
}
class! {
    EXT_TOPLEVEL "ExtToplevel", mod ext_toplevel {
        qt: "qs::wayland::toplevel::ExtToplevel";
        kind: Kind::Abstract("ExtToplevels must be acquired from the ExtToplevelList.");
        state: |_| Rc::new(Listed::default());
        props {
            IDENTIFIER "identifier": Ty::String, flag::CONSTANT | flag::READONLY;
            APP_ID "appId": Ty::String, flag::READONLY;
            TITLE "title": Ty::String, flag::READONLY;
        }
        signals {
            CLOSED "closed";
        }
    }
}
#[derive(Default)]
struct Listed(Cell<u64>);
impl Native for Listed {}
class! {
    EXT_LIST "ExtToplevelList", mod ext_list {
        qt: "qs::wayland::toplevel::ExtToplevelListQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(ExtList::default());
        props {
            TOPLEVELS "toplevels": Ty::Object("ObjectModel"), flag::CONSTANT | flag::READONLY;
        }
    }
}
#[derive(Default)]
struct ExtList(RefCell<Option<Hold>>);
impl Native for ExtList {
    fn begin(&self, o: &Obj) {
        model(o, ext_list::TOPLEVELS);
        let Some(desktop) = compositor(o) else { return };
        let weak = o.downgrade();
        let heard = Rc::new(move |event| {
            if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                listed(&o, event)
            }
        });
        self.0.replace(desktop.watch_toplevels(ToplevelList::Listed, heard));
    }
}
fn listed(o: &Obj, event: ToplevelEvent) {
    let find = |id| rows(o, ext_list::TOPLEVELS).into_iter().find(|t| t.state::<Listed>().unwrap().0.get() == id);
    match event {
        ToplevelEvent::Changed(new) => {
            let known = find(new.id);
            let t = known.clone().unwrap_or_else(|| child(o, &EXT_TOPLEVEL));
            t.state::<Listed>().unwrap().0.set(new.id);
            let mut all = Together::default();
            all.set(&t, ext_toplevel::IDENTIFIER, new.identifier);
            all.set(&t, ext_toplevel::APP_ID, new.app_id);
            all.set(&t, ext_toplevel::TITLE, new.title);
            all.tell();
            if known.is_none() {
                append(o, ext_list::TOPLEVELS, &t)
            }
        }
        ToplevelEvent::Closed(id) => {
            let Some(t) = find(id) else { return };
            t.emit(ext_toplevel::CLOSED, &[]);
            remove(o, ext_list::TOPLEVELS, &t);
            t.destroy_later()
        }
    }
}
class! {
    SCREENCOPY "ScreencopyView": item::ITEM, mod screencopy {
        qt: "qs::wayland::screencopy::ScreencopyView";
        state: |_| Rc::new(View::default());
        props {
            SOURCE "captureSource": Ty::Object("");
            CURSOR "paintCursor": Ty::Bool;
            LIVE "live": Ty::Bool;
            CONTENT "hasContent": Ty::Bool, flag::READONLY;
            SIZE "sourceSize": Ty::IntSize, flag::READONLY;
            CONSTRAINT "constraintSize": Ty::Size;
        }
        signals {
            STOPPED "stopped";
        }
        methods {
            "captureFrame" => |o, _| {
                match &*o.state::<View>().unwrap().capture.borrow() {
                    Some(c) => c.next(),
                    None => o.warn("Cannot capture frame, as no recording context is ready."),
                }
                Ok(Value::Undefined)
            };
        }
    }
}
#[derive(Default)]
struct View {
    capture: RefCell<Option<Rc<dyn Capture>>>,
    /// The size of the texture, and how it stands.
    picture: Cell<((u32, u32), Turn)>,
    /// Where the end of the source is heard of.
    source: RefCell<Option<(WeakObj, u64)>>,
}
impl Native for View {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Picture)
    }
    fn complete(&self, o: &Obj) {
        if o.obj(screencopy::SOURCE).is_some() {
            self.start(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            screencopy::SOURCE => {
                self.forget_source();
                self.stop(o);
                let Some(source) = o.obj(s) else { return };
                self.follow(o, &source);
                if o.is_complete() {
                    self.start(o)
                }
            }
            screencopy::CURSOR if self.capture.borrow().is_some() => self.start(o),
            screencopy::LIVE if o.flag(s) => {
                if let Some(c) = &*self.capture.borrow() {
                    c.next()
                }
            }
            screencopy::SIZE | screencopy::CONSTRAINT => fit(o),
            _ => {}
        }
    }
    fn leaving(&self, _: &Obj) {
        self.forget_source();
        self.capture.take();
    }
}
impl View {
    fn follow(&self, o: &Obj, source: &Obj) {
        let ends = if source.is_class(&EXT_TOPLEVEL) {
            ext_toplevel::CLOSED
        } else if source.is_class(&wayland::TOP) {
            wayland::GONE
        } else if source.is_class(&SCREEN) {
            screen::DESTROYED
        } else {
            return;
        };
        let weak = o.downgrade();
        let ended = source.on(ends, move |source, _| {
            let (weak, gone) = (weak.clone(), source.downgrade());
            source.engine().later(move || {
                if let Some(o) = weak.upgrade().filter(|o| o.obj(screencopy::SOURCE).is_none_or(|s| gone.is(&s))) {
                    o.set(screencopy::SOURCE, Value::Null)
                }
            })
        });
        self.source.replace(Some((source.downgrade(), ended)));
    }
    fn forget_source(&self) {
        if let Some((source, id)) = self.source.take() {
            source.disconnect(id);
        }
    }
    fn start(&self, o: &Obj) {
        self.stop(o);
        let source = o.obj(screencopy::SOURCE).and_then(|s| match s.state::<Listed>() {
            Some(listed) => Some(CaptureSource::Toplevel(listed.0.get())),
            None if let Some(id) = wayland::foreign_id(&s) => Some(CaptureSource::Toplevel(id)),
            None => screen_id(&s).map(CaptureSource::Screen),
        });
        let weak = o.downgrade();
        let heard = Rc::new(move |event| {
            if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                o.state::<View>().unwrap().heard(&o, event)
            }
        });
        let capture = source
            .zip(compositor(o))
            .and_then(|(source, desktop)| desktop.capture(source, o.flag(screencopy::CURSOR), heard));
        let Some(capture) = capture else {
            return o.warn("Capture source set to non captureable object.");
        };
        self.capture.replace(Some(capture.clone()));
        capture.next()
    }
    fn stop(&self, o: &Obj) {
        if self.capture.take().is_some() {
            o.set(screencopy::CONTENT, false);
            o.set(screencopy::SIZE, Value::IntSize(Size::new(-1., -1.)));
            item::update(o)
        }
    }
    fn heard(&self, o: &Obj, event: CaptureEvent) {
        let CaptureEvent::Frame { size, turn } = event else {
            self.stop(o);
            return o.emit(screencopy::STOPPED, &[]);
        };
        self.picture.set((size, turn));
        item::update(o);
        let (w, h) = if turn.quarters % 2 == 0 { size } else { (size.1, size.0) };
        o.set(screencopy::SIZE, Value::IntSize(Size::new(w.into(), h.into())));
        o.set(screencopy::CONTENT, true)
    }
}
/// The largest of a shape that fits into `within`, as `QSizeF::scale` has it: a view without a constraint has one of
/// -1 by -1.
fn largest(shape: Size, within: Size) -> Size {
    if shape == Size::default() {
        return within;
    }
    let w = within.h * shape.w / shape.h;
    if w <= within.w { Size::new(w, within.h) } else { Size::new(within.w, within.w * shape.h / shape.w) }
}
fn fit(o: &Obj) {
    let size = |s| o.get(s).as_size().unwrap_or_default();
    let (own, most) = (size(screencopy::SIZE), size(screencopy::CONSTRAINT));
    // With one side only, dux-qt-runtime divides the other by it as it is.
    let fits = match (most.w != 0., most.h != 0.) {
        (true, true) => largest(own, most),
        (true, false) => Size::new(most.w, own.h / most.w),
        (false, true) => Size::new(own.w / most.h, most.h),
        (false, false) => own,
    };
    item::set_implicit_size(o, fits.w, fits.h)
}
struct Picture;
impl item::Visual for Picture {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let view = o.state::<View>().unwrap();
        let Some(capture) = view.capture.borrow().clone().filter(|_| o.flag(screencopy::CONTENT)) else { return };
        let ((w, h), turn) = view.picture.get();
        let area = item::local_rect(o);
        let (x, y) = (area.w / 2., area.h / 2.);
        let mirror = Affine::scale(if turn.mirrored { -1. } else { 1. }, 1.);
        let upright = mirror.then_inner(Affine::rotate(90. * f64::from(turn.quarters)));
        let within = upright.map_rect(area);
        let shape = Size::new(w.into(), h.into());
        let size = largest(shape, Size::new(within.w, within.h));
        if size.w > 0. && size.h > 0. {
            list.cmds.push(Cmd::Save { transform: Affine::translate(x, y).then_inner(upright), opacity: 1. });
            list.cmds.push(Cmd::from(ImageCmd {
                source: TextureSource::External(capture.texture()),
                src: Rect::new(0., 0., shape.w, shape.h),
                dst: Rect::new(-size.w / 2., -size.h / 2., size.w, size.h),
                radii: [0.; 4],
                sampling: Sampling::default(),
                tint: Color::WHITE,
            }));
            list.cmds.push(Cmd::Restore);
        }
        // Only a view that is drawn needs the next one.
        if o.flag(screencopy::LIVE) {
            capture.next()
        }
    }
}
#[test]
fn no_compositor() {
    let o = crate::tests::qml(
        r#"import Quickshell.Wayland
        Scope {
            IdleInhibitor { enabled: true }
            IdleMonitor { id: idle; timeout: 1 }
            ShortcutInhibitor { id: inhibit; enabled: true }
            ScreencopyView { id: capture; live: true }
            WlSessionLock { id: lock; WlSessionLockSurface { Item {} } }
            property bool safe: !!lock.surface && !lock.secure && !lock.locked && !idle.isIdle
                && !inhibit.active && !capture.hasContent
                && Screencopy.canCaptureToplevels === false && Screencopy.canCaptureExtToplevels === false
                && ExtToplevelList.toplevels.values.length === 0
        }"#,
    );
    assert!(o.get_named("safe").unwrap().truthy());
}
