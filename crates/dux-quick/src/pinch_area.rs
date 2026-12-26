//! `PinchArea`: two fingers on one item, or a trackpad's gesture, that scale, turn and move an item.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, builtin::QT_OBJECT, class, qt_api};
use dux_scene::{Point, TouchPhase};

use crate::item::{ITEM, item as i, parent_item};
use crate::mouse::FAR;
use crate::pointer::{self, Phase, Pointer, to_local};
use crate::scene::{self, Input};

const X_AXIS: u32 = 1;
const Y_AXIS: u32 = 2;

class! {
    pub PINCH_AREA "PinchArea": ITEM, mod area {
        state: |_| Rc::new(Pinching::default());
        props {
            // Hides the item's: what is in a disabled area stays enabled.
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            PINCH "pinch": Ty::Group(&PINCH), flag::READONLY | flag::CONSTANT;
        }
        signals {
            STARTED "pinchStarted"("pinch");
            UPDATED "pinchUpdated"("pinch");
            FINISHED "pinchFinished"("pinch");
            SMART_ZOOM "smartZoom"("pinch");
        }
    }
}

class! {
    pub PINCH "Pinch": QT_OBJECT, mod pinch {
        state: |_| Rc::new(Limits);
        props {
            TARGET "target": Ty::Object("Item"), flag::RESET;
            MINIMUM_SCALE "minimumScale": Ty::Real => Def::Num(1.0);
            MAXIMUM_SCALE "maximumScale": Ty::Real => Def::Num(1.0);
            MINIMUM_ROTATION "minimumRotation": Ty::Real;
            MAXIMUM_ROTATION "maximumRotation": Ty::Real;
            DRAG_AXIS "dragAxis": Ty::Enum("Axis");
            MINIMUM_X "minimumX": Ty::Real => Def::Num(-FAR);
            MAXIMUM_X "maximumX": Ty::Real => Def::Num(FAR);
            MINIMUM_Y "minimumY": Ty::Real => Def::Num(-FAR);
            MAXIMUM_Y "maximumY": Ty::Real => Def::Num(FAR);
            ACTIVE "active": Ty::Bool, flag::READONLY;
        }
        enums {
            "Axis" { NoDrag = 0, XAxis = 1, YAxis = 2, XAndYAxis = 3, XandYAxis = 3 }
        }
    }
}

class! {
    pub PINCH_EVENT "QQuickPinchEvent": QT_OBJECT, mod event {
        kind: Kind::Abstract("");
        props {
            CENTER "center": Ty::Point, flag::READONLY | flag::FINAL;
            START_CENTER "startCenter": Ty::Point, flag::READONLY | flag::FINAL;
            PREVIOUS_CENTER "previousCenter": Ty::Point, flag::READONLY | flag::FINAL;
            SCALE "scale": Ty::Real, flag::READONLY | flag::FINAL;
            PREVIOUS_SCALE "previousScale": Ty::Real, flag::READONLY | flag::FINAL;
            ANGLE "angle": Ty::Real, flag::READONLY | flag::FINAL;
            PREVIOUS_ANGLE "previousAngle": Ty::Real, flag::READONLY | flag::FINAL;
            ROTATION "rotation": Ty::Real, flag::READONLY | flag::FINAL;
            POINT1 "point1": Ty::Point, flag::READONLY | flag::FINAL;
            START_POINT1 "startPoint1": Ty::Point, flag::READONLY | flag::FINAL;
            POINT2 "point2": Ty::Point, flag::READONLY | flag::FINAL;
            START_POINT2 "startPoint2": Ty::Point, flag::READONLY | flag::FINAL;
            POINT_COUNT "pointCount": Ty::Int, flag::READONLY | flag::FINAL;
            ACCEPTED "accepted": Ty::Bool, flag::FINAL => Def::Bool(true);
        }
    }
}

struct Limits;

impl Native for Limits {
    fn reset(&self, p: &Obj, slot: Slot) -> bool {
        if slot == pinch::TARGET {
            p.set(slot, Value::Null);
        }
        slot == pinch::TARGET
    }
}

/// How the fingers are, in the scene.
#[derive(Clone, Copy, Default)]
struct Shape {
    center: Point,
    points: [Point; 2],
    scale: f64,
    angle: f64,
    /// How far they turned since the start, clockwise.
    rotation: f64,
}

/// How the target was when the pinch started.
#[derive(Clone, Copy)]
struct Pose {
    at: Point,
    scale: f64,
    rotation: f64,
}

impl Default for Pose {
    fn default() -> Self {
        Self { at: Point::default(), scale: 1.0, rotation: 0.0 }
    }
}

impl Pose {
    fn of(t: &Obj) -> Self {
        Self { at: Point::new(t.num(i::X), t.num(i::Y)), scale: t.num(i::SCALE), rotation: t.num(i::ROTATION) }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Idle,
    /// Two fingers are down, and may begin to pinch.
    Ready,
    Pinching,
    /// Refused by the code: nothing more until all fingers are up.
    Refused,
}

#[derive(Clone, Copy, Default)]
struct Pinch {
    stage: Stage,
    pressed: [Point; 2],
    /// Where the fingers were when there were two first.
    ready: [Point; 2],
    center: Point,
    spread: f64,
    last: Shape,
    pose: Pose,
}

#[derive(Default)]
struct Pinching {
    fingers: RefCell<Pinch>,
    pad: RefCell<Pinch>,
    frame: Cell<u64>,
}

struct Area;

fn state(o: &Obj) -> &Pinching {
    o.state().expect("only pinch areas pinch")
}

impl Native for Pinching {
    fn begin(&self, o: &Obj) {
        scene::set_input(o, &Area);
        scene::set_touch(o, true);
        scene::set_filters(o, true);
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == area::ENABLED && !o.flag(slot) {
            self.forget(o);
        }
    }
}

fn target(o: &Obj) -> Option<(Obj, Obj)> {
    let p = o.has_group(area::PINCH).then(|| o.group(area::PINCH))??;
    let t = p.obj(pinch::TARGET)?;
    Some((p, t))
}

fn set_active(o: &Obj, on: bool) {
    if let Some((p, _)) = target(o) {
        p.set(pinch::ACTIVE, on);
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn middle(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// Counter-clockwise, as Qt has it.
fn angle([a, b]: [Point; 2]) -> f64 {
    let degrees = -(b.y - a.y).atan2(b.x - a.x).to_degrees();
    if degrees == -180.0 { 180.0 } else { degrees + 0.0 }
}

/// The shorter way around.
fn turned(from: f64, to: f64) -> f64 {
    match from - to {
        d if d > 180.0 => d - 360.0,
        d if d < -180.0 => d + 360.0,
        d => d,
    }
}

/// The last limit wins when they cross.
fn between(n: f64, low: f64, high: f64) -> f64 {
    n.max(low).min(high)
}

fn is_far(o: &Obj, p: &Pinch, points: [Point; 2]) -> bool {
    let far = qt_api::drag_distance(o.engine());
    let moved = |n: usize| (points[n].x - p.ready[n].x).abs().max((points[n].y - p.ready[n].y).abs());
    let spread = distance(points[0], points[1]) - distance(p.ready[0], p.ready[1]);
    moved(0).max(moved(1)).max(spread.abs()) >= far
}

/// Tells of a pinch. `false` when the code refuses it.
fn tell(o: &Obj, signal: SigId, p: &Pinch, now: Shape, count: usize) -> bool {
    if !o.is_listened(signal) {
        return true;
    }
    let ev = Obj::of(o.engine(), &PINCH_EVENT);
    let places = [
        (event::CENTER, now.center),
        (event::START_CENTER, p.center),
        (event::PREVIOUS_CENTER, p.last.center),
        (event::POINT1, now.points[0]),
        (event::POINT2, now.points[1]),
        (event::START_POINT1, p.pressed[0]),
        (event::START_POINT2, p.pressed[1]),
    ];
    for (slot, at) in places {
        ev.set_quiet(slot, Value::Point(to_local(o, at)));
    }
    let numbers = [
        (event::SCALE, now.scale),
        (event::PREVIOUS_SCALE, p.last.scale),
        (event::ANGLE, now.angle),
        (event::PREVIOUS_ANGLE, p.last.angle),
        (event::ROTATION, now.rotation),
        (event::POINT_COUNT, count as f64),
    ];
    for (slot, n) in numbers {
        ev.set_quiet(slot, n);
    }
    o.emit(signal, &[Value::Object(ev.clone())]);
    ev.flag(event::ACCEPTED)
}

fn apply(o: &Obj, p: &Pinch, now: Shape) {
    let Some((limits, t)) = target(o) else { return };
    let limited = |n: f64, low: Slot, high: Slot| between(n, limits.num(low), limits.num(high));
    let local = |at: Point| parent_item(&t).map_or(at, |o| to_local(&o, at));
    let (from, to) = (local(p.center), local(now.center));
    t.set(i::SCALE, limited(p.pose.scale * now.scale, pinch::MINIMUM_SCALE, pinch::MAXIMUM_SCALE));
    let axis = limits.num(pinch::DRAG_AXIS) as u32;
    if axis & X_AXIS != 0 {
        t.set(i::X, limited(p.pose.at.x + to.x - from.x, pinch::MINIMUM_X, pinch::MAXIMUM_X));
    }
    if axis & Y_AXIS != 0 {
        t.set(i::Y, limited(p.pose.at.y + to.y - from.y, pinch::MINIMUM_Y, pinch::MAXIMUM_Y));
    }
    let (low, high) = (limits.num(pinch::MINIMUM_ROTATION), limits.num(pinch::MAXIMUM_ROTATION));
    if (low..=high).contains(&p.pose.rotation) {
        t.set(i::ROTATION, between(p.pose.rotation + now.rotation, low, high));
    }
}

impl Pinching {
    fn forget(&self, o: &Obj) {
        self.fingers.take();
        scene::set_keeps_grab(o, false);
    }

    fn handle(&self, o: &Obj, fingers: &[Pointer], frame: u64) {
        if self.frame.replace(frame) == frame {
            return;
        }
        let down: Vec<&Pointer> = fingers.iter().filter(|p| p.phase != Phase::Release).collect();
        let Some(first) = down.first() else { return self.finish(o) };
        let mut p = *self.fingers.borrow();
        if p.stage == Stage::Refused {
            return;
        }
        let points = [first.scene, down.get(1).unwrap_or(first).scene];
        let is_new = |f: &&Pointer| f.phase == Phase::Press && f.frame == frame;
        if down.len() == 2 && down.iter().any(is_new) {
            if p.stage == Stage::Idle {
                p.ready = points;
            }
            p.stage = Stage::Ready;
            p.pressed = [down[0].press, down[1].press];
            *self.fingers.borrow_mut() = p;
        }
        match p.stage {
            Stage::Ready if down.len() == 2 && is_far(o, &p, points) => self.start(o, p, points),
            Stage::Pinching => self.update(o, &p, points, first, down.len()),
            _ => {}
        }
    }

    fn start(&self, o: &Obj, mut p: Pinch, points: [Point; 2]) {
        (p.center, p.spread) = (middle(points[0], points[1]), distance(points[0], points[1]));
        p.last = Shape { center: p.center, points, scale: 1.0, angle: angle(points), rotation: 0.0 };
        p.stage = Stage::Pinching;
        scene::set_keeps_grab(o, true);
        *self.fingers.borrow_mut() = p;
        if !tell(o, area::STARTED, &p, p.last, 2) {
            self.fingers.borrow_mut().stage = Stage::Refused;
            return;
        }
        if let Some((_, t)) = target(o) {
            self.fingers.borrow_mut().pose = Pose::of(&t);
            set_active(o, true);
        }
    }

    fn update(&self, o: &Obj, p: &Pinch, points: [Point; 2], first: &Pointer, count: usize) {
        let mut now = Shape { points, ..p.last };
        if count > 1 {
            now.center = middle(points[0], points[1]);
            now.angle = angle(points);
            now.rotation += turned(p.last.angle, now.angle);
            if p.spread > 0.0 {
                now.scale = distance(points[0], points[1]) / p.spread;
            }
        } else if first.frame == self.frame.get() {
            now.center.x += first.scene.x - first.last.x;
            now.center.y += first.scene.y - first.last.y;
        }
        self.fingers.borrow_mut().last = now;
        tell(o, area::UPDATED, p, now, count);
        if !o.is_destroyed() {
            apply(o, p, now);
        }
    }

    fn finish(&self, o: &Obj) {
        let p = *self.fingers.borrow();
        self.forget(o);
        if p.stage != Stage::Pinching {
            return;
        }
        tell(o, area::FINISHED, &p, p.last, 0);
        if !o.is_destroyed() {
            set_active(o, false);
        }
    }

    /// Qt tells of the scale and of the turn one after the other.
    fn gesture(&self, o: &Obj, at: Point, scale: f64, degrees: f64) {
        let mut p = *self.pad.borrow();
        if p.stage == Stage::Refused {
            return;
        }
        if p.stage == Stage::Idle {
            let start = Shape { center: at, points: [at; 2], scale: 1.0, ..Shape::default() };
            p = Pinch { stage: Stage::Pinching, pressed: [at; 2], center: at, last: start, ..Pinch::default() };
            if let Some((_, t)) = target(o) {
                p.pose = Pose::of(&t);
            }
            let now = Shape { scale, angle: degrees, ..start };
            *self.pad.borrow_mut() = Pinch { last: now, ..p };
            set_active(o, true);
            if !tell(o, area::STARTED, &p, now, 2) {
                self.pad.borrow_mut().stage = Stage::Refused;
                return;
            }
            return apply_turned(o, &p, now);
        }
        let now = Shape { scale, angle: degrees, ..p.last };
        self.pad.borrow_mut().last = now;
        tell(o, area::UPDATED, &p, now, 2);
        apply_turned(o, &p, now);
    }

    fn end_gesture(&self, o: &Obj) {
        let mut p = self.pad.take();
        if p.stage == Stage::Idle {
            return;
        }
        // Qt has no center by then, but the angle as the rotation.
        p.last.center = Point::default();
        let now = Shape { rotation: p.last.angle, ..p.last };
        tell(o, area::FINISHED, &p, now, 0);
        if !o.is_destroyed() {
            set_active(o, false);
        }
    }
}

fn apply_turned(o: &Obj, p: &Pinch, now: Shape) {
    if !o.is_destroyed() {
        apply(o, p, Shape { rotation: now.angle, ..now });
    }
}

impl Input for Area {
    fn touch(&self, o: &Obj, e: &Pointer) -> bool {
        if !o.flag(area::ENABLED) {
            return false;
        }
        if let Some(s) = scene::of(o) {
            state(o).handle(o, &s.fingers_of(o, e), e.frame);
        }
        true
    }

    /// Two fingers on the same item in here are the area's.
    fn filter(&self, o: &Obj, child: &Obj, e: &Pointer) -> bool {
        if !e.is_touch() || !o.flag(area::ENABLED) {
            return false;
        }
        let Some(s) = scene::of(o) else { return false };
        let fingers = s.fingers_of(child, e);
        if fingers.iter().filter(|p| p.phase != Phase::Release).count() < 2 {
            return false;
        }
        fingers.iter().for_each(|p| s.grab(p.id, o));
        state(o).handle(o, &fingers, e.frame);
        true
    }

    fn canceled(&self, o: &Obj) {
        state(o).forget(o);
    }

    fn pinch(&self, o: &Obj, e: &pointer::Pinch) -> bool {
        if !o.flag(area::ENABLED) {
            return false;
        }
        let s = state(o);
        match e.phase {
            TouchPhase::Begin => {
                s.pad.take();
            }
            TouchPhase::Update => {
                let last = s.pad.borrow().last;
                let before = if s.pad.borrow().stage == Stage::Idle { 1.0 } else { last.scale };
                if e.scale != before {
                    s.gesture(o, e.scene, e.scale, last.angle);
                }
                if e.rotation != last.angle && !o.is_destroyed() {
                    s.gesture(o, e.scene, e.scale, e.rotation);
                }
            }
            TouchPhase::End | TouchPhase::Cancel => s.end_gesture(o),
        }
        true
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("PinchArea", &PINCH_AREA), ("Pinch", &PINCH)]);
}
