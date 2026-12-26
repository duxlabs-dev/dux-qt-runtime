//! `WheelHandler`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Atom, Engine, Native, Obj, Value, class};
use dux_scene::{Point, ScrollPhase};

use crate::events;
use crate::handlers::{self, SINGLE_POINT, handler};
use crate::item::{self, is_item, item as i, parent_item};
use crate::pointer::{Handling, Wheel, to_local};

const HORIZONTAL: f64 = 1.0;
/// `angleDelta` counts eighths of a degree.
const EIGHTHS: f64 = 8.0;
const NOTCH: f64 = 15.0;

class! {
    pub WHEEL_HANDLER "WheelHandler": SINGLE_POINT, mod wheels {
        state: |_| Rc::new(Turning::default());
        props {
            ORIENTATION "orientation": Ty::Enum("Orientation") => Def::Num(2.0);
            INVERTIBLE "invertible": Ty::Bool => Def::Bool(true);
            ACTIVE_TIMEOUT "activeTimeout": Ty::Real => Def::Num(0.1);
            ROTATION "rotation": Ty::Real;
            ROTATION_SCALE "rotationScale": Ty::Real => Def::Num(1.0);
            PROPERTY "property": Ty::String;
            TARGET_SCALE_MULTIPLIER "targetScaleMultiplier": Ty::Real => Def::Num(1.259_921_049_894_873_2);
            TARGET_TRANSFORM_AROUND_CURSOR "targetTransformAroundCursor": Ty::Bool => Def::Bool(true);
            BLOCKING "blocking": Ty::Bool => Def::Bool(true);
        }
        signals {
            WHEEL "wheel"("event");
        }
    }
}

#[derive(Default)]
struct Turning {
    timer: Cell<Option<u64>>,
}

struct Turns;

impl Native for Turning {
    dux_engine::renew!();

    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Turns);
        h.set_quiet(handlers::device_handler::ACCEPTED_DEVICES, 1.0);
    }

    fn leaving(&self, h: &Obj) {
        if let Some(id) = self.timer.take() {
            h.engine().cancel(id);
        }
    }
}

/// On Linux Qt's events of a touchpad are a mouse's: doc.qt.io/qt-6/qml-qtquick-wheelhandler.html.
pub(crate) fn is_pad(w: &Wheel) -> bool {
    cfg!(not(target_os = "linux")) && w.is_gesture()
}

/// Until the fingers lift from the touchpad. For a wheel, until it rests.
fn stay_active(h: &Obj, phase: ScrollPhase) {
    let t: &Turning = h.state().expect("only wheel handlers turn");
    if let Some(id) = t.timer.take() {
        h.engine().cancel(id);
    }
    if phase == ScrollPhase::None {
        let me = h.downgrade();
        let after = Duration::try_from_secs_f64(h.num(wheels::ACTIVE_TIMEOUT).clamp(0.0, 3600.0)).unwrap_or_default();
        let id = h.engine().after(after, move || {
            if let Some(h) = me.upgrade().filter(|h| !h.is_destroyed()) {
                h.state::<Turning>().expect("it is one").timer.set(None);
                h.set(handler::ACTIVE, false);
            }
        });
        t.timer.set(Some(id));
    }
    h.set(handler::ACTIVE, true);
}

/// Changes the property of the target that the wheel is for.
fn turn_target(h: &Obj, by: f64, at: Point) {
    let name = h.string(wheels::PROPERTY);
    let Some(target) = h.obj(handler::TARGET).filter(|_| !name.is_empty() && by != 0.0) else { return };
    let Some(slot) = target.ty().slot(Atom::new(&name)) else { return };
    if slot != i::SCALE || !is_item(&target) {
        let to = target.num(slot) + by;
        return target.set(slot, to);
    }
    let was = target.num(slot);
    let to = was * h.num(wheels::TARGET_SCALE_MULTIPLIER).powf(by / NOTCH);
    let hold = |o: &Obj| parent_item(o).map(|p| (item::map(o, Some(&p)), to_local(o, at), p));
    let before = hold(&target).and_then(|(m, local, p)| Some((m?.map(local), local, p)));
    target.set(slot, to);
    let Some((fixed, local, p)) = before.filter(|_| h.flag(wheels::TARGET_TRANSFORM_AROUND_CURSOR)) else { return };
    if let Some(m) = item::map(&target, Some(&p)) {
        let now = m.map(local);
        let place = Point::new(target.num(i::X) + fixed.x - now.x, target.num(i::Y) + fixed.y - now.y);
        item::set_position(&target, place);
    }
}

impl Handling for Turns {
    fn wheel(&self, h: &Obj, w: &Wheel) -> bool {
        if !handlers::wants_wheel(h, w) {
            return false;
        }
        let Some(o) = handlers::item_of(h) else { return false };
        let turned = if h.num(wheels::ORIENTATION) == HORIZONTAL { w.angle.x } else { w.angle.y };
        if turned == 0.0 && !h.flag(handler::ACTIVE) {
            return false;
        }
        let flip = if w.inverted && !h.flag(wheels::INVERTIBLE) { -1.0 } else { 1.0 };
        let by = turned * flip / EIGHTHS * h.num(wheels::ROTATION_SCALE);
        stay_active(h, w.phase);
        h.set_quiet(wheels::ROTATION, h.num(wheels::ROTATION) + by);
        h.announce(wheels::ROTATION);
        let ev = events::of_wheel(h.engine(), w, to_local(&o, w.scene));
        let blocks = h.flag(wheels::BLOCKING);
        h.emit(wheels::WHEEL, &[Value::Object(ev)]);
        if !h.is_destroyed() {
            turn_target(h, by, w.scene);
        }
        if w.phase == ScrollPhase::End && !h.is_destroyed() {
            h.set(handler::ACTIVE, false);
        }
        // What `onWheel` makes of `accepted` changes nothing in Qt.
        blocks
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("WheelHandler", &WHEEL_HANDLER)]);
}
