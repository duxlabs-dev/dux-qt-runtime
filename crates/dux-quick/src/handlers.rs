//! Pointer handlers: what all of them share. The kinds are in `taps`, `drags` and `wheels`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Error, Native, Obj, SigId, Slot, Value, WeakObj, builtin::QT_OBJECT, class, qt_api};
use dux_scene::{CursorShape, Point, Size};

use crate::devices::{self, FINGER, GENERIC, MOUSE, TOUCH_PAD, TOUCH_SCREEN, UNIQUE_ID, event_point};
use crate::item::is_item;
use crate::pointer::{Grab, Handling, Pointer, Wheel, to_local};
use crate::reach;
use crate::scene::{self, Scene, station};

pub(crate) const ANY_MODIFIERS: f64 = -33_554_432.0;

const FROM_SAME_TYPE: u32 = 1;
const FROM_OTHER_TYPE: u32 = 2;
const FROM_ITEMS: u32 = 4;
const APPROVES_SAME_TYPE: u32 = 16;
const APPROVES_OTHER_TYPE: u32 = 32;

class! {
    pub POINTER_HANDLER "PointerHandler": QT_OBJECT, mod handler {
        kind: Kind::Abstract("PointerHandler is an abstract base class");
        state: |_| Rc::new(Base::default());
        props {
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            ACTIVE "active": Ty::Bool, flag::READONLY;
            TARGET "target": Ty::Object("Item");
            PARENT "parent": Ty::Object("Item");
            GRAB_PERMISSIONS "grabPermissions": Ty::Enum("GrabPermissions") => Def::Num(246.0);
            MARGIN "margin": Ty::Real;
            DRAG_THRESHOLD "dragThreshold": Ty::Int, flag::RESET => Def::Num(10.0);
            CURSOR_SHAPE "cursorShape": Ty::Enum("CursorShape"), flag::RESET;
        }
        signals {
            GRAB_CHANGED "grabChanged"("transition", "point");
            CANCELED "canceled"("point");
            GRAB_PERMISSION_CHANGED "grabPermissionChanged";
        }
        enums {
            "GrabPermissions" {
                TakeOverForbidden = 0, CanTakeOverFromHandlersOfSameType = 1,
                CanTakeOverFromHandlersOfDifferentType = 2, CanTakeOverFromItems = 4, CanTakeOverFromAnything = 15,
                ApprovesTakeOverByHandlersOfSameType = 16, ApprovesTakeOverByHandlersOfDifferentType = 32,
                ApprovesTakeOverByItems = 64, ApprovesCancellation = 128, ApprovesTakeOverByAnything = 240
            }
        }
    }
}

class! {
    pub DEVICE_HANDLER "PointerDeviceHandler": POINTER_HANDLER, mod device_handler {
        kind: Kind::Abstract("");
        props {
            ACCEPTED_DEVICES "acceptedDevices": Ty::Enum("DeviceType") => Def::Num(2_147_483_647.0);
            ACCEPTED_POINTER_TYPES "acceptedPointerTypes": Ty::Enum("PointerType") => Def::Num(32767.0);
            ACCEPTED_BUTTONS "acceptedButtons": Ty::Enum("MouseButton") => Def::Num(1.0);
            ACCEPTED_MODIFIERS "acceptedModifiers": Ty::Enum("KeyboardModifier") => Def::Num(ANY_MODIFIERS);
        }
        methods {
            "setAcceptedDevices(QInputDevice::DeviceTypes)" => |h, a| accept(h, device_handler::ACCEPTED_DEVICES, a);
            "setAcceptedPointerTypes(QPointingDevice::PointerTypes)" => |h, a| accept(h, device_handler::ACCEPTED_POINTER_TYPES, a);
            "setAcceptedButtons(Qt::MouseButtons)" => |h, a| accept(h, device_handler::ACCEPTED_BUTTONS, a);
            "setAcceptedModifiers(Qt::KeyboardModifiers)" => |h, a| accept(h, device_handler::ACCEPTED_MODIFIERS, a);
        }
    }
}

class! {
    pub SINGLE_POINT "SinglePointHandler": DEVICE_HANDLER, mod single {
        kind: Kind::Abstract("");
        props {
            POINT "point": Ty::Group(&HANDLER_POINT), flag::READONLY;
        }
    }
}

class! {
    /// Of a handler, as a group.
    pub HANDLER_POINT "QQuickHandlerPoint": QT_OBJECT, mod point {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Local);
        props {
            ID "id": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(-1.0);
            UNIQUE_ID "uniqueId": Ty::Group(&UNIQUE_ID), flag::READONLY | flag::FINAL;
            POSITION "position": Ty::Point, flag::READONLY | flag::COMPUTED | flag::FINAL;
            SCENE_POSITION "scenePosition": Ty::Point, flag::READONLY | flag::FINAL;
            PRESS_POSITION "pressPosition": Ty::Point, flag::READONLY | flag::COMPUTED | flag::FINAL;
            SCENE_PRESS_POSITION "scenePressPosition": Ty::Point, flag::READONLY | flag::FINAL;
            SCENE_GRAB_POSITION "sceneGrabPosition": Ty::Point, flag::READONLY | flag::FINAL;
            PRESSED_BUTTONS "pressedButtons": Ty::Enum("MouseButton"), flag::READONLY | flag::FINAL;
            MODIFIERS "modifiers": Ty::Enum("KeyboardModifier"), flag::READONLY | flag::FINAL;
            VELOCITY "velocity": Ty::Vec2, flag::READONLY | flag::FINAL;
            ROTATION "rotation": Ty::Real, flag::READONLY | flag::FINAL;
            PRESSURE "pressure": Ty::Real, flag::READONLY | flag::FINAL;
            ELLIPSE_DIAMETERS "ellipseDiameters": Ty::Size, flag::READONLY | flag::FINAL;
            DEVICE "device": Ty::Object("PointerDevice"), flag::READONLY | flag::FINAL;
        }
    }
}

fn accept(h: &Obj, slot: Slot, args: &[Value]) -> Result<Value, Error> {
    if let Some(v) = args.first() {
        h.set(slot, v.number());
    }
    Ok(Value::Undefined)
}

#[derive(Default)]
struct Base {
    kind: Cell<Option<&'static dyn Handling>>,
    /// The item it is with.
    at: RefCell<WeakObj>,
    /// Whether code chose a `target`: without, it is the parent.
    targeted: Cell<bool>,
    shaped: Cell<bool>,
    placing: Cell<bool>,
}

/// Gives a kind of handler its input. For `Native::begin`.
pub(crate) fn set_kind(h: &Obj, kind: &'static dyn Handling) {
    base(h).kind.set(Some(kind));
}

fn base(h: &Obj) -> &Base {
    h.state().expect("only handlers handle pointers")
}

/// The item a handler works for.
pub(crate) fn item_of(h: &Obj) -> Option<Obj> {
    if h.is_class(&POINTER_HANDLER) { h.obj(handler::PARENT) } else { None }
}

pub(crate) fn handling(h: &Obj) -> Option<&'static dyn Handling> {
    if h.is_class(&POINTER_HANDLER) { base(h).kind.get() } else { None }
}

pub(crate) fn scene_of(h: &Obj) -> Option<Scene> {
    scene::of(&item_of(h)?)
}

/// Something became part of an item. Handlers begin to work for it.
pub(crate) fn belong(h: &Obj, o: &Obj) {
    if h.is_class(&POINTER_HANDLER) && item_of(h).is_none() {
        h.set_quiet(handler::PARENT, Value::Object(o.clone()));
        attach(h);
    }
}

fn attach(h: &Obj) {
    let b = base(h);
    detach(h);
    let (Some(o), Some(kind)) = (item_of(h), b.kind.get()) else { return };
    station(&o).handlers.borrow_mut().push((h.downgrade(), kind));
    crate::mouse::take_all_buttons(&o);
    reach::forget(&o);
    *b.at.borrow_mut() = o.downgrade();
    if !b.targeted.get() {
        h.set_quiet(handler::TARGET, Value::Object(o.clone()));
    }
    if let Some(s) = scene::of(&o) {
        s.look_again();
    }
}

fn detach(h: &Obj) {
    let Some(o) = base(h).at.take().upgrade() else { return };
    if let Some(s) = scene::of(&o) {
        s.dismiss(h);
    }
    station(&o).handlers.borrow_mut().retain(|(w, _)| !w.is(h) && w.upgrade().is_some());
    reach::forget(&o);
}

impl Native for Base {
    dux_engine::renew!();

    fn changed(&self, h: &Obj, slot: Slot, _: &Value) {
        match slot {
            handler::PARENT => attach(h),
            // It keeps the points it has until they are let go.
            handler::ENABLED | handler::CURSOR_SHAPE => look_again(h),
            handler::MARGIN => {
                if let Some(o) = item_of(h) {
                    reach::forget(&o);
                }
            }
            // Qt's signal is spelled unlike the property.
            handler::GRAB_PERMISSIONS => h.emit(handler::GRAB_PERMISSION_CHANGED, &[]),
            _ => {}
        }
    }

    fn filter(&self, h: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            handler::TARGET => self.targeted.set(true),
            // The arrow is the default, so `changed` never hears of the first one.
            handler::CURSOR_SHAPE if !self.placing.get() && !self.shaped.replace(true) => look_again(h),
            _ => {}
        }
        Some(value)
    }

    fn reset(&self, h: &Obj, slot: Slot) -> bool {
        match slot {
            handler::CURSOR_SHAPE => {
                self.placing.set(true);
                h.set(slot, 0.0);
                self.placing.set(false);
                self.shaped.set(false);
                look_again(h);
            }
            handler::DRAG_THRESHOLD => h.set(slot, qt_api::drag_distance(h.engine())),
            _ => return false,
        }
        true
    }

    fn begin(&self, h: &Obj) {
        h.set_quiet(handler::DRAG_THRESHOLD, qt_api::drag_distance(h.engine()));
    }

    fn adopted(&self, h: &Obj, parent: &Obj) {
        if let Some(o) = item_in(parent) {
            belong(h, &o);
        }
    }

    fn complete(&self, h: &Obj) {
        if let Some(o) = h.parent().and_then(|p| item_in(&p)) {
            belong(h, &o);
        }
    }

    fn leaving(&self, h: &Obj) {
        detach(h);
    }
}

/// An item itself, or a window's content.
fn item_in(o: &Obj) -> Option<Obj> {
    if is_item(o) { Some(o.clone()) } else { scene::owned_by(o).map(|s| s.content().clone()) }
}

fn look_again(h: &Obj) {
    if let Some(s) = scene_of(h) {
        s.look_again();
    }
}

pub(crate) fn cursor(h: &Obj) -> Option<CursorShape> {
    (base(h).shaped.get() && h.flag(handler::ENABLED)).then(|| CursorShape(h.num(handler::CURSOR_SHAPE) as u32))
}

fn allows_modifiers(h: &Obj, now: u32) -> bool {
    let wanted = h.num(device_handler::ACCEPTED_MODIFIERS);
    wanted == ANY_MODIFIERS || wanted as i64 as u32 == now
}

fn allows_device(h: &Obj, device: u32, pointer: u32) -> bool {
    h.num(device_handler::ACCEPTED_DEVICES) as u32 & device != 0
        && h.num(device_handler::ACCEPTED_POINTER_TYPES) as u32 & pointer != 0
}

/// Whether a handler is for the device, the button and the modifiers of an event.
pub(crate) fn wants(h: &Obj, e: &Pointer) -> bool {
    follows(h, e) && (e.is_touch() || h.num(device_handler::ACCEPTED_BUTTONS) as u32 & e.button != 0)
}

/// The same for a pointer without a button.
pub(crate) fn follows(h: &Obj, e: &Pointer) -> bool {
    let (device, pointer) = if e.is_touch() { (TOUCH_SCREEN, FINGER) } else { (MOUSE, GENERIC) };
    h.flag(handler::ENABLED) && allows_device(h, device, pointer) && allows_modifiers(h, e.modifiers)
}

pub(crate) fn wants_wheel(h: &Obj, w: &Wheel) -> bool {
    let (device, pointer) = if crate::wheels::is_pad(w) { (TOUCH_PAD, FINGER) } else { (MOUSE, GENERIC) };
    let scrolls = !w.is_gesture() || h.num(device_handler::ACCEPTED_DEVICES) as u32 & TOUCH_PAD != 0;
    h.flag(handler::ENABLED) && scrolls && allows_device(h, device, pointer) && allows_modifiers(h, w.modifiers)
}

pub(crate) fn wants_pinch(h: &Obj) -> bool {
    h.flag(handler::ENABLED) && allows_device(h, TOUCH_PAD, FINGER)
}

/// Gets the point for a handler alone, when everyone else agrees.
pub(crate) fn take(h: &Obj, id: u64) -> bool {
    let Some(s) = scene_of(h) else { return false };
    let mine = h.num(handler::GRAB_PERMISSIONS) as u32;
    let agreed = match s.grabber(id) {
        None => true,
        Some(g) if g == *h => return true,
        Some(g) if is_item(&g) => mine & FROM_ITEMS != 0 && (!scene::keeps_grab(&g) || scrolls(&g, h)),
        Some(g) => {
            let same = g.ty().printed(h.engine()) == h.ty().printed(h.engine());
            let (from, approves) =
                if same { (FROM_SAME_TYPE, APPROVES_SAME_TYPE) } else { (FROM_OTHER_TYPE, APPROVES_OTHER_TYPE) };
            mine & from != 0 && g.num(handler::GRAB_PERMISSIONS) as u32 & approves != 0
        }
    };
    if agreed {
        s.grab(id, h);
    }
    agreed
}

/// Whether `h` is in something like a list, which can't keep the point from what it scrolls.
pub(crate) fn scrolls(list: &Obj, h: &Obj) -> bool {
    is_item(list) && scene::filters(list) && item_of(h).is_some_and(|o| o != *list && scene::is_within(&o, list))
}

pub(crate) fn tell_grab(h: &Obj, how: Grab, e: &Pointer) {
    if h.is_listened(handler::GRAB_CHANGED) {
        h.emit(handler::GRAB_CHANGED, &[Value::Number(f64::from(how as u32)), Value::Object(event_point(h, e))]);
    }
}

pub(crate) fn tell_canceled(h: &Obj, e: &Pointer) {
    if h.is_listened(handler::CANCELED) {
        h.emit(handler::CANCELED, &[Value::Object(event_point(h, e))]);
    }
}

// Points

/// Where a handler's point is and was pressed for its item, which dragging moves.
struct Local;

impl Native for Local {
    fn renew(&mut self) -> bool {
        true
    }

    fn read(&self, p: &Obj, slot: Slot) -> Value {
        let pressed = slot == point::PRESS_POSITION;
        let scene = p.get(if pressed { point::SCENE_PRESS_POSITION } else { point::SCENE_POSITION });
        let item = p.parent().filter(|_| p.num(point::ID) >= 0.0).and_then(|h| item_of(&h));
        match (scene, item) {
            (Value::Point(at), Some(o)) => Value::Point(to_local(&o, at)),
            (scene, _) => scene,
        }
    }
}

fn values(h: &Obj, e: &Pointer) -> Vec<(Slot, Value)> {
    vec![
        (point::ID, Value::Number(e.number() as f64)),
        (point::SCENE_POSITION, Value::Point(e.scene)),
        (point::SCENE_PRESS_POSITION, Value::Point(e.press)),
        (point::SCENE_GRAB_POSITION, Value::Point(e.press)),
        (point::PRESSED_BUTTONS, f64::from(e.buttons).into()),
        (point::MODIFIERS, f64::from(e.modifiers).into()),
        (point::VELOCITY, Value::Vec2([e.velocity.x as f32, e.velocity.y as f32])),
        (point::PRESSURE, e.pressure.into()),
        (point::ELLIPSE_DIAMETERS, Value::Size(Size::default())),
        (point::DEVICE, Value::Object(devices::of(h.engine(), e))),
    ]
}

fn nowhere() -> Vec<(Slot, Value)> {
    let at = |s| (s, Value::Point(Point::default()));
    vec![
        (point::ID, Value::Number(-1.0)),
        at(point::SCENE_POSITION),
        at(point::SCENE_PRESS_POSITION),
        at(point::SCENE_GRAB_POSITION),
        (point::PRESSED_BUTTONS, 0.0.into()),
        (point::MODIFIERS, 0.0.into()),
        (point::VELOCITY, Value::Vec2([0.0; 2])),
        (point::PRESSURE, 0.0.into()),
    ]
}

/// What a handler's `point` or `centroid` has to announce.
#[must_use]
pub(crate) struct Moved(Obj, Slot, Vec<Slot>);

impl Moved {
    pub(crate) fn tell(self) {
        if !self.2.is_empty() {
            self.announce();
        }
    }

    pub(crate) fn announce(self) {
        let Self(h, slot, changed) = self;
        let Some(p) = h.group(slot) else { return };
        changed.into_iter().for_each(|s| p.announce(s));
        h.announce(slot);
    }
}

/// Stores a point, or that there is none. The handler tells when it is its turn.
pub(crate) fn put_point(h: &Obj, slot: Slot, e: Option<&Pointer>) -> Moved {
    let Some(p) = h.group(slot) else { return Moved(h.clone(), slot, Vec::new()) };
    let mut changed = Vec::new();
    for (s, v) in e.map_or_else(nowhere, |e| values(h, e)) {
        if !p.get(s).same(&v) {
            p.set_quiet(s, v);
            changed.push(s);
            match s {
                point::SCENE_POSITION => changed.push(point::POSITION),
                point::SCENE_PRESS_POSITION => changed.push(point::PRESS_POSITION),
                _ => {}
            }
        }
    }
    Moved(h.clone(), slot, changed)
}

/// For handlers with an own way to say how far something changed.
pub(crate) fn tell_changed(h: &Obj, slot: Slot, by: Value) {
    h.emit(SigId::changed(slot), &[by]);
}

pub(crate) fn has_room(h: &Obj, e: &Pointer) -> bool {
    item_of(h).is_some_and(|o| crate::pointer::reaches(&o, e.scene, h.num(handler::MARGIN).max(0.0)))
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("PointerHandler", &POINTER_HANDLER)]);
}
