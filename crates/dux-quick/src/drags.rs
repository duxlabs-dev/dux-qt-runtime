//! `DragHandler`, and the points of handlers that take several.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, builtin::QT_OBJECT, class};
use dux_scene::Point;

use crate::handlers::{self, DEVICE_HANDLER, HANDLER_POINT, handler, put_point, scene_of, take, wants};
use crate::item::{self, is_item, item as i, parent_item};
use crate::mouse;
use crate::pointer::{Grab, Handling, Phase, Pointer, to_local};
use crate::scene::{self, Scene};

const SNAP_AUTO: u32 = 1;
const SNAP_IF_OUTSIDE: u32 = 2;
const SNAP_ALWAYS: u32 = 3;

class! {
    pub MULTI_POINT "MultiPointHandler": DEVICE_HANDLER, mod multi {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Points::default());
        props {
            MINIMUM_POINT_COUNT "minimumPointCount": Ty::Int => Def::Num(2.0);
            MAXIMUM_POINT_COUNT "maximumPointCount": Ty::Int, flag::RESET => Def::Num(-1.0);
            CENTROID "centroid": Ty::Group(&HANDLER_POINT), flag::READONLY;
        }
    }
}

class! {
    pub DRAG_AXIS "QQuickDragAxis": QT_OBJECT, mod axis {
        kind: Kind::Abstract("DragAxis is only available as a grouped property of DragHandler or PinchHandler.");
        state: |_| Rc::new(Limits);
        props {
            MINIMUM "minimum": Ty::Real => Def::Num(-f64::MAX);
            MAXIMUM "maximum": Ty::Real => Def::Num(f64::MAX);
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            ACTIVE_VALUE "activeValue": Ty::Real, flag::READONLY;
        }
    }
}

class! {
    pub DRAG_HANDLER "DragHandler": MULTI_POINT, mod drag {
        state: |_| Rc::new(Dragging::default());
        props {
            X_AXIS "xAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            Y_AXIS "yAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            TRANSLATION "translation": Ty::Vec2, flag::READONLY;
            ACTIVE_TRANSLATION "activeTranslation": Ty::Vec2, flag::READONLY;
            PERSISTENT_TRANSLATION "persistentTranslation": Ty::Vec2;
            SNAP_MODE "snapMode": Ty::Enum("SnapMode") => Def::Num(1.0);
        }
        enums {
            "SnapMode" { NoSnap = 0, SnapAuto = 1, SnapIfPressedOutsideTarget = 2, SnapAlways = 3 }
        }
    }
}

struct Limits;

impl Native for Limits {
    fn changed(&self, a: &Obj, slot: Slot, _: &Value) {
        if let Some(h) = a.parent() {
            crate::pinches::limit_changed(&h, a, slot);
        }
    }
}

/// The points a handler of several has, as they were last.
#[derive(Default)]
pub(crate) struct Points(pub RefCell<Vec<Pointer>>);

impl Native for Points {
    fn reset(&self, h: &Obj, slot: Slot) -> bool {
        if slot != multi::MAXIMUM_POINT_COUNT {
            return false;
        }
        h.set(slot, h.num(multi::MINIMUM_POINT_COUNT));
        true
    }
}

pub(crate) fn points(h: &Obj) -> &RefCell<Vec<Pointer>> {
    &h.state::<Points>().expect("only handlers of several points keep them").0
}

/// Notes a point and those that changed with it. Gives them, or none when the handler heard of them with another
/// or has nothing to do with them.
pub(crate) fn note(h: &Obj, e: &Pointer) -> Vec<Pointer> {
    let Some(s) = scene_of(h) else { return Vec::new() };
    s.together(e).into_iter().filter(|p| note_one(&s, h, p)).collect()
}

fn note_one(s: &Scene, h: &Obj, e: &Pointer) -> bool {
    let known = points(h).borrow().iter().position(|p| p.id == e.id);
    if let Some(n) = known {
        let old = std::mem::replace(&mut points(h).borrow_mut()[n], e.clone());
        return !e.is_touch() || old.frame != e.frame;
    }
    if e.phase != Phase::Press || !wants(h, e) || !handlers::has_room(h, e) {
        return false;
    }
    points(h).borrow_mut().push(e.clone());
    s.grab_passive(e.id, h);
    true
}

pub(crate) fn released(points: &[Pointer]) -> Vec<u64> {
    points.iter().filter(|p| p.phase == Phase::Release && p.buttons == 0).map(|p| p.id).collect()
}

/// The middle of the points.
pub(crate) fn centroid(h: &Obj) -> Option<Pointer> {
    let all = points(h).borrow();
    let mut middle = all.first()?.clone();
    let mean = |f: fn(&Pointer) -> Point| {
        let sum = all.iter().map(f).fold(Point::default(), |a, b| Point::new(a.x + b.x, a.y + b.y));
        Point::new(sum.x / all.len() as f64, sum.y / all.len() as f64)
    };
    (middle.scene, middle.press, middle.velocity) = (mean(|p| p.scene), mean(|p| p.press), mean(|p| p.velocity));
    Some(middle)
}

/// Whether there are as many points as the handler is for. With one more it does nothing.
pub(crate) fn enough(h: &Obj) -> bool {
    let (least, most) = (h.num(multi::MINIMUM_POINT_COUNT), h.num(multi::MAXIMUM_POINT_COUNT));
    (least..=most.max(least)).contains(&(points(h).borrow().len() as f64))
}

/// Whether enough points are down, and everyone lets this handler have them.
pub(crate) fn take_all(h: &Obj) -> bool {
    let ids: Vec<u64> = points(h).borrow().iter().map(|p| p.id).collect();
    enough(h) && ids.into_iter().all(|id| take(h, id))
}

#[derive(Default)]
struct Dragging {
    /// Where the target and the persistent translation were when it began.
    target: Cell<Point>,
    before: Cell<Point>,
    /// Whether its item kept the grab already.
    kept: Cell<bool>,
}

const AXES: [(Slot, Slot); 2] = [(drag::X_AXIS, i::X), (drag::Y_AXIS, i::Y)];

pub(crate) fn vec2(p: Point) -> Value {
    Value::Vec2([p.x as f32, p.y as f32])
}

fn point_in(h: &Obj, slot: Slot) -> Point {
    if let Value::Vec2([x, y]) = h.get(slot) { Point::new(f64::from(x), f64::from(y)) } else { Point::default() }
}

pub(crate) fn has_axis(h: &Obj, slot: Slot) -> bool {
    !h.has_group(slot) || h.group(slot).is_none_or(|g| g.flag(axis::ENABLED))
}

pub(crate) fn limit(h: &Obj, slot: Slot, n: f64) -> f64 {
    let Some(g) = h.has_group(slot).then(|| h.group(slot)).flatten() else { return n };
    n.min(g.num(axis::MAXIMUM)).max(g.num(axis::MINIMUM))
}

pub(crate) fn target_of(h: &Obj) -> Option<Obj> {
    h.obj(handler::TARGET).filter(|t| !t.is_destroyed() && is_item(t))
}

/// Without the part along an axis that is off.
pub(crate) fn along(h: &Obj, [x, y]: [Slot; 2], by: Point) -> Point {
    Point::new(if has_axis(h, x) { by.x } else { 0.0 }, if has_axis(h, y) { by.y } else { 0.0 })
}

impl Dragging {
    fn activate(&self, h: &Obj, c: &Pointer) {
        self.before.set(point_in(h, drag::PERSISTENT_TRANSLATION));
        if let Some(t) = target_of(h) {
            self.target.set(self.start_of(h, &t, c));
        }
        if let Some(o) = handlers::item_of(h) {
            self.kept.set(scene::keeps_grab(&o));
            // An area only keeps what it drags itself.
            scene::set_keeps_grab(&o, self.kept.get() || !mouse::is_area(&o) || mouse::has_drag_target(&o));
        }
        h.set(handler::ACTIVE, true);
        self.move_target(h, c);
    }

    fn start_of(&self, h: &Obj, t: &Obj, c: &Pointer) -> Point {
        let outside = !item::contains(t, to_local(t, c.press));
        let snaps = match h.num(drag::SNAP_MODE) as u32 {
            SNAP_AUTO => outside && handlers::item_of(h).as_ref() != Some(t),
            SNAP_IF_OUTSIDE => outside,
            SNAP_ALWAYS => true,
            _ => false,
        };
        if !snaps {
            return Point::new(t.num(i::X), t.num(i::Y));
        }
        let at = parent_item(t).map_or(c.press, |p| to_local(&p, c.press));
        Point::new(at.x - t.num(i::WIDTH) / 2.0, at.y - t.num(i::HEIGHT) / 2.0)
    }

    fn move_target(&self, h: &Obj, c: &Pointer) {
        let Some(t) = target_of(h) else { return };
        let local = |p| parent_item(&t).map_or(p, |o| to_local(&o, p));
        let (from, to, start) = (local(c.press), local(c.scene), self.target.get());
        for ((slot, place), n) in AXES.into_iter().zip([start.x + to.x - from.x, start.y + to.y - from.y]) {
            if has_axis(h, slot) {
                t.set(place, limit(h, slot, n));
            }
        }
    }

    fn translate(&self, h: &Obj, c: &Pointer) {
        let was = point_in(h, drag::ACTIVE_TRANSLATION);
        let now = along(h, [drag::X_AXIS, drag::Y_AXIS], Point::new(c.scene.x - c.press.x, c.scene.y - c.press.y));
        let by = Point::new(now.x - was.x, now.y - was.y);
        if by == Point::default() {
            return;
        }
        let before = self.before.get();
        let sum = Point::new(limit(h, drag::X_AXIS, before.x + now.x), limit(h, drag::Y_AXIS, before.y + now.y));
        h.set_quiet(drag::TRANSLATION, vec2(now));
        h.set_quiet(drag::ACTIVE_TRANSLATION, vec2(now));
        h.set_quiet(drag::PERSISTENT_TRANSLATION, vec2(sum));
        for ((slot, _), (now, by)) in AXES.into_iter().zip([(now.x, by.x), (now.y, by.y)]) {
            if by != 0.0
                && h.has_group(slot)
                && let Some(g) = h.group(slot)
            {
                g.set_quiet(axis::ACTIVE_VALUE, now);
                handlers::tell_changed(&g, axis::ACTIVE_VALUE, by.into());
            }
        }
        for slot in [drag::TRANSLATION, drag::ACTIVE_TRANSLATION, drag::PERSISTENT_TRANSLATION] {
            handlers::tell_changed(h, slot, vec2(by));
        }
        self.move_target(h, c);
    }
}

fn deactivate(h: &Obj) {
    if !h.flag(handler::ACTIVE) {
        return;
    }
    h.set_quiet(drag::TRANSLATION, vec2(Point::default()));
    h.set_quiet(drag::ACTIVE_TRANSLATION, vec2(Point::default()));
    for (slot, _) in AXES.into_iter().filter(|(s, _)| h.has_group(*s)) {
        if let Some(g) = h.group(slot) {
            g.set_quiet(axis::ACTIVE_VALUE, 0.0);
        }
    }
    if let Some(o) = handlers::item_of(h) {
        scene::set_keeps_grab(&o, dragging(h).kept.get());
    }
    h.set(handler::ACTIVE, false);
}

struct Drags;

impl Native for Dragging {
    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Drags);
        h.set_quiet(multi::MINIMUM_POINT_COUNT, 1.0);
        h.set_quiet(multi::MAXIMUM_POINT_COUNT, 1.0);
    }
}

fn dragging(h: &Obj) -> &Dragging {
    h.state().expect("only drag handlers drag")
}

/// One finger too many ends a drag for good, but one that hasn't begun may still begin when it lifts.
fn give_up(h: &Obj) {
    let Some(s) = scene_of(h).filter(|_| h.flag(handler::ACTIVE)) else { return };
    for p in points(h).take() {
        s.ungrab(p.id, h);
    }
    release(h, &[]);
}

fn release(h: &Obj, ids: &[u64]) {
    points(h).borrow_mut().retain(|p| !ids.contains(&p.id));
    if !enough(h) {
        deactivate(h);
    }
    let left = centroid(h);
    put_point(h, multi::CENTROID, left.as_ref()).tell();
}

impl Handling for Drags {
    fn hides_press(&self) -> bool {
        true
    }

    fn pointer(&self, h: &Obj, e: &Pointer) {
        let new = note(h, e);
        if new.is_empty() {
            return;
        }
        let Some(c) = centroid(h) else { return };
        let moved = put_point(h, multi::CENTROID, Some(&c));
        let gone = released(&new);
        if !gone.is_empty() {
            return release(h, &gone);
        }
        moved.tell();
        if !enough(h) {
            return give_up(h);
        }
        if new.iter().all(|p| p.phase != Phase::Move) {
            return;
        }
        if h.flag(handler::ACTIVE) {
            return dragging(h).translate(h, &c);
        }
        let went = Point::new(c.scene.x - c.press.x, c.scene.y - c.press.y);
        let by = along(h, [drag::X_AXIS, drag::Y_AXIS], went);
        let farthest = |p: Point| p.x.abs().max(p.y.abs());
        let rather_across = farthest(by) < farthest(went);
        if !rather_across && farthest(by) > h.num(handler::DRAG_THRESHOLD) && take_all(h) {
            dragging(h).activate(h, &c);
        }
    }

    fn grab_changed(&self, h: &Obj, how: Grab, e: &Pointer) {
        if matches!(how, Grab::Cancel | Grab::CancelPassive) {
            release(h, &[e.id]);
            handlers::tell_canceled(h, e);
        } else if how == Grab::Ungrab {
            release(h, &[e.id]);
        }
        handlers::tell_grab(h, how, e);
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("DragHandler", &DRAG_HANDLER)]);
}
