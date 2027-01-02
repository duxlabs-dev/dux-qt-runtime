//! `Screen` and the entries of `Qt.application.screens`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, class, coerce::arg, valuetype::logical_dpi};
use dux_scene::Screen;

use crate::host;
use crate::item::{self, is_item};
use crate::scene::{self, Scene, SceneChange};

const MM_PER_INCH: f64 = 25.4;

const LANDSCAPE: u32 = 2;

class! {
    pub SCREEN_INFO "QQuickScreenInfo": dux_engine::builtin::QT_OBJECT, mod info {
        kind: Kind::Abstract(
            "ScreenInfo can only be used via the attached property, or by retrieving it from Application's screens property."
        );
        state: |_| Rc::new(Info::default());
        props {
            NAME "name": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            MANUFACTURER "manufacturer": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            MODEL "model": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            SERIAL_NUMBER "serialNumber": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            WIDTH "width": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HEIGHT "height": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            AVAILABLE_WIDTH "desktopAvailableWidth": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            AVAILABLE_HEIGHT "desktopAvailableHeight": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            LOGICAL_PIXEL_DENSITY "logicalPixelDensity": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            PIXEL_DENSITY "pixelDensity": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            DEVICE_PIXEL_RATIO "devicePixelRatio": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            PRIMARY_ORIENTATION "primaryOrientation": Ty::Enum("ScreenOrientation"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            ORIENTATION "orientation": Ty::Enum("ScreenOrientation"), flag::READONLY | flag::COMPUTED | flag::FINAL;
            VIRTUAL_X "virtualX": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
            VIRTUAL_Y "virtualY": Ty::Int, flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
        signals {
            DESKTOP_GEOMETRY_CHANGED "desktopGeometryChanged";
        }
    }
}

class! {
    pub SCREEN "Screen", mod screen {
        kind: Kind::Abstract("Screen can only be used via the attached property.");
        attached: ATTACHED;
    }
}

class! {
    ATTACHED "QQuickScreenAttached": SCREEN_INFO, mod attached {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Follow::default());
        methods {
            "angleBetween(int,int)" => |_, a| Ok(Value::Number(angle(&arg(a, 0), &arg(a, 1))));
        }
    }
}

/// Between two `Qt.ScreenOrientation`: portrait 1, landscape 2, and both upside down 4 and 8.
fn angle(a: &Value, b: &Value) -> f64 {
    let turn = |v: &Value| f64::from((v.number() as u32).max(1).trailing_zeros());
    if a.number() == 0.0 || b.number() == 0.0 {
        return 0.0;
    }
    (turn(b) - turn(a)).rem_euclid(4.0) * 90.0
}

/// Of a `QQuickScreenInfo`: the screen it is about.
#[derive(Default)]
struct Info(RefCell<Option<Screen>>);

impl Native for Info {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if let Some(f) = o.state::<Follow>() {
            f.start(o);
            if slot == info::DEVICE_PIXEL_RATIO
                && let Some(ratio) = f.ratio(o)
            {
                return Value::Number(ratio);
            }
            *self.0.borrow_mut() = f.screen(o);
        }
        let known = self.0.borrow();
        known.as_ref().map_or_else(
            || dux_engine::types::initial(&o.ty().props[slot].ty, dux_engine::Def::Zero),
            |s| value(s, slot),
        )
    }
}

fn value(s: &Screen, slot: Slot) -> Value {
    let text = |s: &str| Value::str(s);
    match slot {
        info::NAME => text(&s.name),
        info::MANUFACTURER => text(&s.manufacturer),
        info::MODEL => text(&s.model),
        info::SERIAL_NUMBER => text(&s.serial),
        info::WIDTH => s.geometry.w.into(),
        info::HEIGHT => s.geometry.h.into(),
        info::AVAILABLE_WIDTH => s.available.w.into(),
        info::AVAILABLE_HEIGHT => s.available.h.into(),
        info::LOGICAL_PIXEL_DENSITY => (logical_dpi() / MM_PER_INCH).into(),
        info::PIXEL_DENSITY if s.physical_mm.w > 0.0 => (s.geometry.w / s.physical_mm.w).into(),
        info::PIXEL_DENSITY => (logical_dpi() / MM_PER_INCH).into(),
        info::DEVICE_PIXEL_RATIO => s.scale.into(),
        info::PRIMARY_ORIENTATION => f64::from(if s.geometry.h > s.geometry.w { 1 } else { LANDSCAPE }).into(),
        info::ORIENTATION => f64::from(s.orientation).into(),
        info::VIRTUAL_X => s.geometry.x.into(),
        info::VIRTUAL_Y => s.geometry.y.into(),
        _ => unreachable!("a screen has no other properties"),
    }
}

/// The screens as they are, or none without a desktop.
pub fn list(e: &Engine) -> Vec<Screen> {
    host::platform(e).map(|p| p.screens()).unwrap_or_default()
}

/// The one with this scene, or the first.
pub fn current(e: &Engine, s: Option<&Scene>) -> Option<Screen> {
    let all = list(e);
    let on = s.and_then(Scene::screen);
    all.iter().find(|x| Some(x.id) == on).or(all.first()).cloned()
}

/// One object for each connected screen, for as long as it is.
#[derive(Default)]
struct Known(RefCell<Vec<(u64, Obj)>>);

pub fn objects(e: &Engine) -> Vec<Obj> {
    let known = e.provided_or(Known::default);
    let now = list(e);
    let mut made = Vec::new();
    for s in &now {
        let old = known.0.borrow().iter().find(|(id, _)| *id == s.id).map(|(_, o)| o.clone());
        let o = old.unwrap_or_else(|| Obj::of(e, &SCREEN_INFO));
        o.set_lasting(true);
        if let Some(i) = o.state::<Info>() {
            *i.0.borrow_mut() = Some(s.clone());
        }
        made.push((s.id, o));
    }
    for (id, o) in known.0.replace(made.clone()) {
        if !made.iter().any(|(other, _)| *other == id) {
            o.set_lasting(false);
        }
    }
    made.into_iter().map(|(_, o)| o).collect()
}

pub fn object_of(s: &Scene) -> Option<Obj> {
    let e = s.engine();
    let id = current(e, Some(s))?.id;
    let all = objects(e);
    list(e).iter().position(|x| x.id == id).and_then(|i| all.get(i).cloned())
}

/// The number of the screen an entry of `Qt.application.screens` stands for.
pub fn id_of(o: &Obj) -> Option<u64> {
    o.state::<Info>()?.0.borrow().as_ref().map(|s| s.id)
}

pub(crate) fn changed(e: &Engine) {
    for o in objects(e) {
        announce_all(&o);
    }
    scene::all(e).iter().for_each(|s| s.tell(SceneChange::Screen));
}

/// In Qt's order.
fn announce_all(o: &Obj) {
    use info::*;
    let first = [
        VIRTUAL_X,
        VIRTUAL_Y,
        WIDTH,
        HEIGHT,
        NAME,
        MANUFACTURER,
        MODEL,
        SERIAL_NUMBER,
        ORIENTATION,
        PRIMARY_ORIENTATION,
    ];
    first.into_iter().for_each(|s| o.announce(s));
    o.emit(DESKTOP_GEOMETRY_CHANGED, &[]);
    let then = [AVAILABLE_WIDTH, AVAILABLE_HEIGHT, LOGICAL_PIXEL_DENSITY, PIXEL_DENSITY, DEVICE_PIXEL_RATIO];
    then.into_iter().for_each(|s| o.announce(s));
}

/// Of `Screen` on an item: tells when the item is on another one.
#[derive(Default)]
struct Follow {
    started: Cell<bool>,
    scene: RefCell<(scene::WeakScene, u64)>,
    /// It has been in a window: out of one it is on no screen then, and before that on the first.
    been: Cell<bool>,
}

pub(crate) fn scene_changed(me: &dux_engine::WeakObj) {
    if let Some(o) = me.upgrade()
        && let Some(f) = o.state::<Follow>()
    {
        f.moved(&o);
    }
}

impl Follow {
    fn screen(&self, o: &Obj) -> Option<Screen> {
        let s = scene_around(o);
        if s.is_none() && self.been.get() { None } else { current(o.engine(), s.as_ref()) }
    }

    /// The scale of its window, or 1 on no screen. None where the screen's own counts.
    fn ratio(&self, o: &Obj) -> Option<f64> {
        match scene_around(o) {
            Some(s) => s.client().window().map(|_| s.scale()),
            None => self.been.get().then_some(1.0),
        }
    }

    /// Going out of its window is told to nobody, as in Qt.
    fn moved(&self, o: &Obj) {
        let been = self.been.get();
        self.watch(o);
        let Some(now) = scene_around(o) else { return };
        let first = current(o.engine(), None);
        let on = current(o.engine(), Some(&now));
        let same = first.as_ref().map(|s| s.id) == on.as_ref().map(|s| s.id);
        if been || !same || self.ratio(o).is_some_and(|r| Some(r) != first.map(|s| s.scale)) {
            announce_all(o);
        }
    }

    fn start(&self, o: &Obj) {
        if self.started.replace(true) {
            return;
        }
        self.watch(o);
        let me = o.downgrade();
        if let Some(p) = o.parent().filter(is_item) {
            item::observe(&p, item::Watch::Screen(me));
        }
    }

    fn watch(&self, o: &Obj) {
        self.stop();
        let Some(s) = scene_around(o) else { return };
        self.been.set(true);
        let me = o.downgrade();
        let id = s.watch(move |_, c| {
            if matches!(c, SceneChange::Screen | SceneChange::Scale)
                && let Some(o) = me.upgrade()
            {
                announce_all(&o);
            }
        });
        *self.scene.borrow_mut() = (s.downgrade(), id);
    }

    fn stop(&self) {
        let (s, id) = self.scene.take();
        s.unwatch(id);
    }
}

impl Native for Follow {
    fn destroyed(&self, _: &Obj) {
        self.stop();
    }
}

/// The scene of the item or window something is attached to.
fn scene_around(o: &Obj) -> Option<Scene> {
    scene::shown_in(&o.parent()?)
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Screen", &SCREEN)]);
    e.register("QtQuick.Window", &["QtQuick"], &[("Screen", &SCREEN)]);
}
