//! `PointerDevice` and `InputDevice`, and the `eventPoint` of signals.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, builtin::QT_OBJECT, class};
use dux_scene::{Point, Size};

use crate::handlers::item_of;
use crate::item::is_item;
use crate::pointer::{Grab, Phase, Pointer, to_local};
use crate::scene;

pub(crate) const MOUSE: u32 = 1;
pub(crate) const TOUCH_SCREEN: u32 = 2;
pub(crate) const TOUCH_PAD: u32 = 4;
pub(crate) const GENERIC: u32 = 1;
pub(crate) const FINGER: u32 = 2;

const CAN_POSITION: f64 = 1.0;

class! {
    pub UNIQUE_ID "QPointingDeviceUniqueId": QT_OBJECT, mod unique {
        kind: Kind::Abstract("");
        props {
            NUMERIC_ID "numericId": Ty::Real, flag::READONLY | flag::CONSTANT => Def::Num(-1.0);
        }
    }
}

class! {
    pub INPUT_DEVICE "InputDevice": QT_OBJECT, mod input {
        kind: Kind::Abstract("InputDevice is only available via read-only properties.");
        props {
            NAME "name": Ty::String, flag::READONLY | flag::CONSTANT;
            TYPE "type": Ty::Enum("DeviceType"), flag::READONLY | flag::CONSTANT;
            CAPABILITIES "capabilities": Ty::Enum("Capability"), flag::READONLY;
            SYSTEM_ID "systemId": Ty::Real, flag::READONLY | flag::CONSTANT;
            SEAT_NAME "seatName": Ty::String, flag::READONLY | flag::CONSTANT;
            AVAILABLE_VIRTUAL_GEOMETRY "availableVirtualGeometry": Ty::Rect, flag::READONLY;
        }
        enums {
            "DeviceType" {
                Unknown = 0, Mouse = 1, TouchScreen = 2, TouchPad = 4, Puck = 8, Stylus = 16, Airbrush = 32,
                Keyboard = 4096, AllDevices = 0x7fff_ffff
            }
            "Capability" {
                None = 0, Position = 1, Area = 2, Pressure = 4, Velocity = 8, NormalizedPosition = 32,
                MouseEmulation = 64, PixelScroll = 128, Scroll = 256, Hover = 512, Rotation = 1024, XTilt = 2048,
                YTilt = 4096, TangentialPressure = 8192, ZPosition = 16384, All = 0x7fff_ffff
            }
        }
    }
}

class! {
    pub POINTER_DEVICE "PointerDevice": INPUT_DEVICE, mod device {
        kind: Kind::Abstract("PointerDevice is only available via read-only properties.");
        props {
            POINTER_TYPE "pointerType": Ty::Enum("PointerType"), flag::READONLY | flag::CONSTANT;
            MAXIMUM_POINTS "maximumPoints": Ty::Int, flag::READONLY | flag::CONSTANT => Def::Num(1.0);
            BUTTON_COUNT "buttonCount": Ty::Int, flag::READONLY | flag::CONSTANT;
            UNIQUE_ID "uniqueId": Ty::Group(&UNIQUE_ID), flag::READONLY | flag::CONSTANT;
        }
        signals {
            GRAB_CHANGED "grabChanged"("grabber", "transition", "event", "point");
        }
        enums {
            "PointerType" {
                Unknown = 0, Generic = 1, Finger = 2, Pen = 4, Eraser = 8, Cursor = 16, Palm = 32,
                AllPointerTypes = 32767
            }
            "GrabTransition" {
                GrabPassive = 1, UngrabPassive = 2, CancelGrabPassive = 3, OverrideGrabPassive = 4, GrabExclusive = 16,
                UngrabExclusive = 32, CancelGrabExclusive = 48
            }
        }
    }
}

class! {
    pub EVENT_POINT "EventPoint": QT_OBJECT, mod point {
        kind: Kind::Abstract("Element is not creatable.");
        state: |p| {
            p.set_quiet(point::ELLIPSE_DIAMETERS, Value::Size(Size::default()));
            Rc::new(Touched)
        };
        props {
            ACCEPTED "accepted": Ty::Bool;
            DEVICE "device": Ty::Object("PointerDevice"), flag::READONLY | flag::CONSTANT;
            ID "id": Ty::Int, flag::READONLY | flag::CONSTANT => Def::Num(-1.0);
            UNIQUE_ID "uniqueId": Ty::Group(&UNIQUE_ID), flag::READONLY | flag::CONSTANT;
            STATE "state": Ty::Enum("State"), flag::READONLY | flag::CONSTANT;
            TIMESTAMP "timestamp": Ty::Real, flag::READONLY | flag::CONSTANT;
            PRESS_TIMESTAMP "pressTimestamp": Ty::Real, flag::READONLY | flag::CONSTANT;
            LAST_TIMESTAMP "lastTimestamp": Ty::Real, flag::READONLY | flag::CONSTANT;
            TIME_HELD "timeHeld": Ty::Real, flag::READONLY | flag::CONSTANT;
            PRESSURE "pressure": Ty::Real, flag::READONLY | flag::CONSTANT => Def::Num(1.0);
            ROTATION "rotation": Ty::Real, flag::READONLY | flag::CONSTANT;
            ELLIPSE_DIAMETERS "ellipseDiameters": Ty::Size, flag::READONLY | flag::CONSTANT;
            VELOCITY "velocity": Ty::Vec2, flag::READONLY | flag::CONSTANT;
            POSITION "position": Ty::Point, flag::READONLY | flag::CONSTANT;
            PRESS_POSITION "pressPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            GRAB_POSITION "grabPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            LAST_POSITION "lastPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            SCENE_POSITION "scenePosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            SCENE_PRESS_POSITION "scenePressPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            SCENE_GRAB_POSITION "sceneGrabPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            SCENE_LAST_POSITION "sceneLastPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            GLOBAL_POSITION "globalPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            GLOBAL_PRESS_POSITION "globalPressPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            GLOBAL_GRAB_POSITION "globalGrabPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
            GLOBAL_LAST_POSITION "globalLastPosition": Ty::Point, flag::READONLY | flag::CONSTANT;
        }
        enums {
            "State" { Unknown = 0, Pressed = 1, Updated = 2, Stationary = 4, Released = 8 }
        }
    }
}

struct Touched;

impl Native for Touched {}

/// Each place for the item, in the scene and on the screen.
const PLACES: [[Slot; 3]; 4] = [
    [point::POSITION, point::SCENE_POSITION, point::GLOBAL_POSITION],
    [point::PRESS_POSITION, point::SCENE_PRESS_POSITION, point::GLOBAL_PRESS_POSITION],
    [point::GRAB_POSITION, point::SCENE_GRAB_POSITION, point::GLOBAL_GRAB_POSITION],
    [point::LAST_POSITION, point::SCENE_LAST_POSITION, point::GLOBAL_LAST_POSITION],
];

/// A point as a signal of an item or handler gives it.
pub(crate) fn event_point(by: &Obj, e: &Pointer) -> Obj {
    let p = Obj::of(by.engine(), &EVENT_POINT);
    let state = match e.phase {
        Phase::Press => 1.0,
        Phase::Move => 2.0,
        Phase::Release => 8.0,
    };
    let numbers = [
        (point::ID, e.number() as f64),
        (point::STATE, state),
        (point::TIMESTAMP, e.time_ms as f64),
        (point::PRESS_TIMESTAMP, e.press_ms as f64),
        (point::LAST_TIMESTAMP, e.last_ms as f64),
        (point::TIME_HELD, e.time_ms.saturating_sub(e.press_ms) as f64 / 1000.0),
        (point::PRESSURE, e.pressure),
    ];
    for (slot, n) in numbers {
        p.set_quiet(slot, n);
    }
    p.set_quiet(point::ACCEPTED, true);
    p.set_quiet(point::DEVICE, Value::Object(of(by.engine(), e)));
    p.set_quiet(point::VELOCITY, Value::Vec2([e.velocity.x as f32, e.velocity.y as f32]));
    let item = if is_item(by) { Some(by.clone()) } else { item_of(by) };
    let origin = item.as_ref().and_then(scene::of).map_or(Point::default(), |s| s.origin());
    for ([local, scene, global], at) in PLACES.into_iter().zip([e.scene, e.press, e.press, e.last]) {
        p.set_quiet(local, Value::Point(item.as_ref().map_or(at, |o| to_local(o, at))));
        p.set_quiet(scene, Value::Point(at));
        p.set_quiet(global, Value::Point(Point::new(at.x + origin.x, at.y + origin.y)));
    }
    p
}

#[derive(Default)]
struct Devices(RefCell<Vec<(u32, Obj)>>);

/// The one object for each type of device.
fn device(e: &Engine, kind: u32) -> Obj {
    let known = e.provided_or(Devices::default);
    if let Some((_, o)) = known.0.borrow().iter().find(|(k, _)| *k == kind) {
        return o.clone();
    }
    let o = Obj::of(e, &POINTER_DEVICE);
    o.set_lasting(true);
    let (pointer, points, buttons, name) = match kind {
        MOUSE => (GENERIC, 1.0, 3.0, "core pointer"),
        TOUCH_PAD => (FINGER, 2.0, 0.0, "touchpad"),
        _ => (FINGER, 10.0, 0.0, "touchscreen"),
    };
    let numbers = [
        (input::TYPE, f64::from(kind)),
        (input::CAPABILITIES, CAN_POSITION),
        (input::SYSTEM_ID, f64::from(kind)),
        (device::POINTER_TYPE, f64::from(pointer)),
        (device::MAXIMUM_POINTS, points),
        (device::BUTTON_COUNT, buttons),
    ];
    for (slot, n) in numbers {
        o.set_quiet(slot, n);
    }
    o.set_quiet(input::NAME, Value::str(name));
    known.0.borrow_mut().push((kind, o.clone()));
    o
}

pub(crate) fn of(e: &Engine, p: &Pointer) -> Obj {
    device(e, if p.is_touch() { TOUCH_SCREEN } else { MOUSE })
}

pub(crate) fn of_wheel(e: &Engine, pad: bool) -> Obj {
    device(e, if pad { TOUCH_PAD } else { MOUSE })
}

pub(crate) fn tell_grab(by: &Obj, how: Grab, e: &Pointer) {
    let d = of(by.engine(), e);
    if d.is_listened(device::GRAB_CHANGED) {
        let point = Value::Object(event_point(by, e));
        d.emit(device::GRAB_CHANGED, &[Value::Object(by.clone()), f64::from(how as u32).into(), Value::Null, point]);
    }
}

pub(crate) fn register(e: &Engine) {
    let all = [
        ("InputDevice", &INPUT_DEVICE),
        ("PointerDevice", &POINTER_DEVICE),
        ("EventPoint", &EVENT_POINT),
        // The names of properties and parameters.
        ("eventPoint", &EVENT_POINT),
        ("pointingDeviceUniqueId", &UNIQUE_ID),
    ];
    e.register("QtQuick", &[], &all);
}
