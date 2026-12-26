//! The objects pointer events are to QML code.

use dux_engine::{Engine, Obj, Value, class};
use dux_scene::Point;

use crate::pointer::{Pointer, Wheel};

/// A mouse event made from a finger: `Qt.MouseEventSynthesizedByQt`.
const BY_TOUCH: f64 = 2.0;

class! {
    pub MOUSE_EVENT "MouseEvent": dux_engine::builtin::QT_OBJECT, mod mouse {
        kind: Kind::Abstract("");
        props {
            X "x": Ty::Real, flag::READONLY | flag::CONSTANT | flag::FINAL;
            Y "y": Ty::Real, flag::READONLY | flag::CONSTANT | flag::FINAL;
            BUTTON "button": Ty::Enum("MouseButton"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            BUTTONS "buttons": Ty::Enum("MouseButton"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            MODIFIERS "modifiers": Ty::Enum("KeyboardModifier"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            SOURCE "source": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL;
            WAS_HELD "wasHeld": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::FINAL;
            IS_CLICK "isClick": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::FINAL;
            ACCEPTED "accepted": Ty::Bool, flag::FINAL => Def::Bool(true);
            FLAGS "flags": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL;
        }
    }
}

class! {
    pub WHEEL_EVENT "WheelEvent": dux_engine::builtin::QT_OBJECT, mod wheel {
        kind: Kind::Abstract("");
        props {
            DEVICE "device": Ty::Object(""), flag::READONLY | flag::CONSTANT | flag::FINAL;
            X "x": Ty::Real, flag::READONLY | flag::CONSTANT | flag::FINAL;
            Y "y": Ty::Real, flag::READONLY | flag::CONSTANT | flag::FINAL;
            ANGLE_DELTA "angleDelta": Ty::IntPoint, flag::READONLY | flag::CONSTANT | flag::FINAL;
            PIXEL_DELTA "pixelDelta": Ty::IntPoint, flag::READONLY | flag::CONSTANT | flag::FINAL;
            PHASE "phase": Ty::Enum("ScrollPhase"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            BUTTONS "buttons": Ty::Enum("MouseButton"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            MODIFIERS "modifiers": Ty::Enum("KeyboardModifier"), flag::READONLY | flag::CONSTANT | flag::FINAL;
            INVERTED "inverted": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::FINAL;
            ACCEPTED "accepted": Ty::Bool, flag::FINAL => Def::Bool(true);
        }
    }
}

pub fn of_mouse(o: &Obj, e: &Pointer) -> Obj {
    let ev = Obj::of(o.engine(), &MOUSE_EVENT);
    let at = e.at(o);
    ev.set_quiet(mouse::X, at.x);
    ev.set_quiet(mouse::Y, at.y);
    ev.set_quiet(mouse::BUTTON, f64::from(e.button));
    ev.set_quiet(mouse::BUTTONS, f64::from(e.buttons));
    ev.set_quiet(mouse::MODIFIERS, f64::from(e.modifiers));
    ev.set_quiet(mouse::SOURCE, if e.is_touch() { BY_TOUCH } else { 0.0 });
    ev
}

pub fn of_wheel(e: &Engine, w: &Wheel, at: Point) -> Obj {
    let ev = Obj::of(e, &WHEEL_EVENT);
    ev.set_quiet(wheel::DEVICE, crate::devices::of_wheel(e, crate::wheels::is_pad(w)));
    ev.set_quiet(wheel::X, at.x);
    ev.set_quiet(wheel::Y, at.y);
    ev.set_quiet(wheel::ANGLE_DELTA, Value::IntPoint(w.angle));
    ev.set_quiet(wheel::PIXEL_DELTA, Value::IntPoint(w.pixels.unwrap_or_default()));
    ev.set_quiet(wheel::PHASE, f64::from(w.phase as u32));
    ev.set_quiet(wheel::BUTTONS, f64::from(w.buttons));
    ev.set_quiet(wheel::MODIFIERS, f64::from(w.modifiers));
    ev.set_quiet(wheel::INVERTED, w.inverted);
    ev
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("MouseEvent", &MOUSE_EVENT), ("WheelEvent", &WHEEL_EVENT)]);
}
