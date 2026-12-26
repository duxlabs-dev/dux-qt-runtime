//! `PinchHandler`: two or more fingers, or a trackpad's gesture, that scale, turn and move an item.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_scene::{Point, TouchPhase};

use crate::drags::{
    DRAG_AXIS, MULTI_POINT, along, axis, centroid, enough, has_axis, limit, multi, note, points, released, take_all,
    target_of, vec2,
};
use crate::handlers::{self, handler, put_point, scene_of, wants_pinch};
use crate::item::{self, item as i, parent_item};
use crate::pointer::{Grab, Handling, Pinch, Pointer, to_local};

class! {
    pub PINCH_HANDLER "PinchHandler": MULTI_POINT, mod pinch {
        state: |_| Rc::new(Pinching::default());
        props {
            SCALE_AXIS "scaleAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            MINIMUM_SCALE "minimumScale": Ty::Real, flag::COMPUTED;
            MAXIMUM_SCALE "maximumScale": Ty::Real, flag::COMPUTED;
            SCALE "scale": Ty::Real, flag::READONLY => Def::Num(1.0);
            ACTIVE_SCALE "activeScale": Ty::Real, flag::READONLY;
            PERSISTENT_SCALE "persistentScale": Ty::Real => Def::Num(1.0);
            ROTATION_AXIS "rotationAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            MINIMUM_ROTATION "minimumRotation": Ty::Real, flag::COMPUTED;
            MAXIMUM_ROTATION "maximumRotation": Ty::Real, flag::COMPUTED;
            ROTATION "rotation": Ty::Real, flag::READONLY;
            ACTIVE_ROTATION "activeRotation": Ty::Real, flag::READONLY;
            PERSISTENT_ROTATION "persistentRotation": Ty::Real;
            X_AXIS "xAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            Y_AXIS "yAxis": Ty::Group(&DRAG_AXIS), flag::READONLY | flag::CONSTANT;
            TRANSLATION "translation": Ty::Vec2, flag::READONLY;
            ACTIVE_TRANSLATION "activeTranslation": Ty::Point, flag::READONLY;
            PERSISTENT_TRANSLATION "persistentTranslation": Ty::Point;
        }
        signals { UPDATED "updated"(); }
    }
}

/// The limits that are properties of the handler and of its axes.
const LIMITS: [(Slot, Slot, Slot); 4] = [
    (pinch::MINIMUM_SCALE, pinch::SCALE_AXIS, axis::MINIMUM),
    (pinch::MAXIMUM_SCALE, pinch::SCALE_AXIS, axis::MAXIMUM),
    (pinch::MINIMUM_ROTATION, pinch::ROTATION_AXIS, axis::MINIMUM),
    (pinch::MAXIMUM_ROTATION, pinch::ROTATION_AXIS, axis::MAXIMUM),
];

/// How things were when a pinch became active.
#[derive(Clone, Copy, Default)]
struct Start {
    scale: f64,
    rotation: f64,
    /// The middle of the points, in the scene, and what the translation is measured from.
    middle: Point,
    origin: Point,
    target: Point,
    /// How far the points were from their middle, all together.
    spread: f64,
}

#[derive(Default)]
struct Pinching {
    start: Cell<Start>,
    /// The middle when the points came together, and their spread.
    formed: Cell<Option<(Point, f64)>>,
    /// The direction of each point from the middle, in degrees.
    angles: RefCell<Vec<(u64, f64)>>,
    turned: Cell<f64>,
}

struct Pinches;

fn pinching(h: &Obj) -> &Pinching {
    h.state().expect("only pinch handlers pinch")
}

fn point_in(h: &Obj, slot: Slot) -> Point {
    if let Value::Point(p) = h.get(slot) { p } else { Point::default() }
}

fn distances(all: &[Pointer], c: Point) -> f64 {
    all.iter().map(|p| (p.scene.x - c.x).hypot(p.scene.y - c.y)).sum()
}

/// The shorter way around.
fn turn(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

impl Native for Pinching {
    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Pinches);
        h.set_quiet(multi::MAXIMUM_POINT_COUNT, 2.0);
        h.set_quiet(handlers::device_handler::ACCEPTED_BUTTONS, 0.0);
    }

    fn read(&self, h: &Obj, slot: Slot) -> Value {
        let Some((_, group, limit)) = LIMITS.into_iter().find(|(s, ..)| *s == slot) else { return Value::Undefined };
        h.group(group).map_or(Value::Undefined, |g| g.get(limit))
    }

    fn filter(&self, h: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if let Some((_, group, limit)) = LIMITS.into_iter().find(|(s, ..)| *s == slot) {
            h.group(group)?.set(limit, value);
            return None;
        }
        match slot {
            pinch::PERSISTENT_SCALE => Some(limit(h, pinch::SCALE_AXIS, value.number()).into()),
            pinch::PERSISTENT_ROTATION => Some(limit(h, pinch::ROTATION_AXIS, value.number()).into()),
            _ => Some(value),
        }
    }

    fn changed(&self, h: &Obj, slot: Slot, _: &Value) {
        match slot {
            pinch::PERSISTENT_SCALE => {
                h.set_quiet(pinch::SCALE, h.num(slot));
                handlers::tell_changed(h, pinch::SCALE, 1.0.into());
            }
            pinch::PERSISTENT_ROTATION => handlers::tell_changed(h, pinch::ROTATION, 0.0.into()),
            pinch::PERSISTENT_TRANSLATION => {
                handlers::tell_changed(h, pinch::TRANSLATION, vec2(Point::default()));
            }
            _ => {}
        }
    }
}

/// A limit of an axis changed: the handler has it as a property too.
pub(crate) fn limit_changed(h: &Obj, axis: &Obj, slot: Slot) {
    if !h.is_class(&PINCH_HANDLER) {
        return;
    }
    for (own, group, limit) in LIMITS {
        if limit == slot && h.has_group(group) && h.group(group).as_ref() == Some(axis) {
            h.announce(own);
        }
    }
}

/// Whether the points moved as a pinch does. Two that go the same way drag, unless both go far enough.
fn is_pinch(h: &Obj, middle: Point, spread_before: f64) -> bool {
    let far = h.num(handler::DRAG_THRESHOLD);
    let all = points(h).borrow();
    let by = |p: &Pointer| Point::new(p.scene.x - p.press.x, p.scene.y - p.press.y);
    let over = all.iter().map(by).filter(|by| by.x.abs() > far || by.y.abs() > far).count();
    if over == 0 || over == all.len() {
        return over > 0;
    }
    let sum = all.iter().map(by).fold(Point::default(), |a, b| Point::new(a.x + b.x, a.y + b.y));
    let mean = along(h, [pinch::X_AXIS, pinch::Y_AXIS], sum);
    let moved = mean.x.hypot(mean.y) / all.len() as f64;
    (distances(&all, middle) - spread_before).abs() > far || moved < far
}

impl Pinching {
    fn activate(&self, h: &Obj, middle: Point, origin: Point, spread: f64) {
        self.start.set(Start {
            scale: h.num(pinch::PERSISTENT_SCALE),
            rotation: h.num(pinch::PERSISTENT_ROTATION),
            middle,
            origin,
            target: target_of(h).map_or(Point::default(), |t| Point::new(t.num(i::X), t.num(i::Y))),
            spread,
        });
        self.turned.set(0.0);
        rest(h);
        h.set(handler::ACTIVE, true);
    }

    /// How far the points turned since the pinch began.
    fn turn(&self, all: &[Pointer], middle: Point) -> f64 {
        let angle = |p: &Pointer| (p.scene.y - middle.y).atan2(p.scene.x - middle.x).to_degrees();
        let now: Vec<(u64, f64)> = all.iter().map(|p| (p.id, angle(p))).collect();
        let before = self.angles.replace(now.clone());
        let was = |id: u64| before.iter().find(|(i, _)| *i == id).map(|(_, a)| *a);
        let sum: f64 = now.iter().filter_map(|(id, a)| Some(turn(was(*id)?, *a))).sum();
        self.turned.set(self.turned.get() + sum / now.len().max(1) as f64);
        self.turned.get()
    }

    fn scale(&self, h: &Obj, active: f64) {
        let before = h.num(pinch::ACTIVE_SCALE);
        let persistent = limit(h, pinch::SCALE_AXIS, self.start.get().scale * active);
        if !has_axis(h, pinch::SCALE_AXIS) || active == before {
            return;
        }
        h.set_quiet(pinch::ACTIVE_SCALE, active);
        h.set_quiet(pinch::SCALE, persistent);
        h.set_quiet(pinch::PERSISTENT_SCALE, persistent);
        let by = if before == 0.0 { active } else { active / before };
        tell_axis(h, pinch::SCALE_AXIS, active, by);
        for slot in [pinch::SCALE, pinch::ACTIVE_SCALE, pinch::PERSISTENT_SCALE] {
            handlers::tell_changed(h, slot, by.into());
        }
    }

    fn rotate(&self, h: &Obj, active: f64) {
        let by = active - h.num(pinch::ACTIVE_ROTATION);
        if !has_axis(h, pinch::ROTATION_AXIS) || by == 0.0 {
            return;
        }
        let persistent = limit(h, pinch::ROTATION_AXIS, self.start.get().rotation + active);
        h.set_quiet(pinch::ACTIVE_ROTATION, active);
        h.set_quiet(pinch::ROTATION, active);
        h.set_quiet(pinch::PERSISTENT_ROTATION, persistent);
        tell_axis(h, pinch::ROTATION_AXIS, active, by);
        for slot in [pinch::ROTATION, pinch::ACTIVE_ROTATION, pinch::PERSISTENT_ROTATION] {
            handlers::tell_changed(h, slot, by.into());
        }
    }

    fn translate(&self, h: &Obj, middle: Point) {
        let (start, before) = (self.start.get(), point_in(h, pinch::ACTIVE_TRANSLATION));
        let all = Point::new(middle.x - start.origin.x, middle.y - start.origin.y);
        let by = Point::new(all.x - before.x, all.y - before.y);
        let now = along(h, [pinch::X_AXIS, pinch::Y_AXIS], all);
        let sum = point_in(h, pinch::PERSISTENT_TRANSLATION);
        let sum = Point::new(
            limit(h, pinch::X_AXIS, sum.x + now.x - before.x),
            limit(h, pinch::Y_AXIS, sum.y + now.y - before.y),
        );
        h.set_quiet(pinch::TRANSLATION, vec2(now));
        h.set_quiet(pinch::ACTIVE_TRANSLATION, Value::Point(now));
        h.set_quiet(pinch::PERSISTENT_TRANSLATION, Value::Point(sum));
        for (slot, now, by) in [(pinch::X_AXIS, now.x, by.x), (pinch::Y_AXIS, now.y, by.y)] {
            if by != 0.0 && has_axis(h, slot) {
                tell_axis(h, slot, now, by);
            }
        }
        for slot in [pinch::TRANSLATION, pinch::ACTIVE_TRANSLATION, pinch::PERSISTENT_TRANSLATION] {
            handlers::tell_changed(h, slot, vec2(by));
        }
    }

    /// Keeps what was in the middle of the points there.
    fn place(&self, h: &Obj) {
        let Some(t) = target_of(h) else { return };
        let (start, by) = (self.start.get(), point_in(h, pinch::ACTIVE_TRANSLATION));
        let (scale, rotation) = (h.num(pinch::PERSISTENT_SCALE), h.num(pinch::PERSISTENT_ROTATION));
        let local = |p| parent_item(&t).map_or(p, |o| to_local(&o, p));
        let (from, to) = (local(start.middle), local(Point::new(start.middle.x + by.x, start.middle.y + by.y)));
        let origin = item::origin(&t);
        let (dx, dy) = (from.x - start.target.x - origin.x, from.y - start.target.y - origin.y);
        let (sin, cos) = (rotation - start.rotation).to_radians().sin_cos();
        let grown = if start.scale == 0.0 { 1.0 } else { scale / start.scale };
        let x = to.x - origin.x - grown * (dx * cos - dy * sin);
        let y = to.y - origin.y - grown * (dx * sin + dy * cos);
        t.set(i::SCALE, scale);
        t.set(i::ROTATION, rotation);
        t.set(i::X, limit(h, pinch::X_AXIS, x));
        t.set(i::Y, limit(h, pinch::Y_AXIS, y));
    }

    fn follow(&self, h: &Obj) {
        let all = points(h).borrow().clone();
        let Some(middle) = centroid(h).map(|c| c.scene) else { return };
        let start = self.start.get();
        let turned = self.turn(&all, middle);
        if start.spread > 0.0 {
            let wanted = distances(&all, middle) / start.spread;
            // The fingers can't pull further than the scale goes.
            let scale = if start.scale == 0.0 {
                wanted
            } else {
                limit(h, pinch::SCALE_AXIS, start.scale * wanted) / start.scale
            };
            self.scale(h, scale);
        }
        self.rotate(h, turned);
        self.finish(h, middle);
    }

    fn finish(&self, h: &Obj, middle: Point) {
        self.translate(h, middle);
        self.place(h);
        h.emit(pinch::UPDATED, &[]);
    }

    fn deactivate(&self, h: &Obj) {
        if !h.flag(handler::ACTIVE) {
            return;
        }
        rest(h);
        h.set(handler::ACTIVE, false);
    }
}

/// Nothing is scaled, turned or moved yet, or any more.
fn rest(h: &Obj) {
    for (group, value) in
        [(pinch::SCALE_AXIS, 1.0), (pinch::ROTATION_AXIS, 0.0), (pinch::X_AXIS, 0.0), (pinch::Y_AXIS, 0.0)]
    {
        if let Some(g) = h.group(group) {
            g.set_quiet(axis::ACTIVE_VALUE, value);
        }
    }
    h.set_quiet(pinch::ACTIVE_SCALE, 1.0);
    h.set_quiet(pinch::ACTIVE_ROTATION, 0.0);
    h.set_quiet(pinch::ROTATION, 0.0);
    h.set_quiet(pinch::TRANSLATION, vec2(Point::default()));
    h.set_quiet(pinch::ACTIVE_TRANSLATION, Value::Point(Point::default()));
}

fn tell_axis(h: &Obj, slot: Slot, now: f64, by: f64) {
    let Some(g) = h.group(slot) else { return };
    g.set_quiet(axis::ACTIVE_VALUE, now);
    handlers::tell_changed(&g, axis::ACTIVE_VALUE, by.into());
}

fn release(h: &Obj, ids: &[u64]) {
    let known = points(h).borrow().len();
    points(h).borrow_mut().retain(|p| !ids.contains(&p.id));
    if points(h).borrow().len() == known {
        return;
    }
    let was_active = h.flag(handler::ACTIVE);
    pinching(h).deactivate(h);
    form(h);
    if !was_active || enough(h) {
        return;
    }
    // The rest may belong to others, and to the next pinch.
    let left: Vec<u64> = points(h).borrow().iter().map(|p| p.id).collect();
    let Some(s) = scene_of(h) else { return };
    for id in left {
        s.ungrab(id, h);
        s.grab_passive(id, h);
    }
}

/// The points became others: measures from here on.
fn form(h: &Obj) {
    let middle = centroid(h).filter(|_| enough(h));
    let formed = middle.as_ref().map(|c| (c.scene, distances(&points(h).borrow(), c.scene)));
    pinching(h).formed.set(formed);
    put_point(h, multi::CENTROID, middle.map(|c| Pointer { press: c.scene, ..c }).as_ref()).tell();
}

impl Handling for Pinches {
    fn pointer(&self, h: &Obj, e: &Pointer) {
        let known = points(h).borrow().len();
        let new = note(h, e);
        if new.is_empty() {
            return;
        }
        let gone = released(&new);
        if !gone.is_empty() {
            return release(h, &gone);
        }
        let p = pinching(h);
        if points(h).borrow().len() != known {
            p.deactivate(h);
            form(h);
        }
        let (Some((origin, spread)), Some(c)) = (p.formed.get(), centroid(h)) else { return };
        let middle = c.scene;
        put_point(h, multi::CENTROID, Some(&Pointer { press: origin, ..c })).tell();
        if h.flag(handler::ACTIVE) {
            if new.iter().any(|p| p.scene != p.last) {
                p.follow(h);
            }
            return;
        }
        if !is_pinch(h, middle, spread) || !take_all(h) {
            return;
        }
        let all = points(h).borrow().clone();
        let origin = if target_of(h).is_some() { middle } else { origin };
        p.turn(&all, middle);
        p.activate(h, middle, origin, distances(&all, middle));
        p.finish(h, middle);
    }

    fn grab_changed(&self, h: &Obj, how: Grab, e: &Pointer) {
        if matches!(how, Grab::Cancel | Grab::CancelPassive) {
            release(h, &[e.id]);
            handlers::tell_canceled(h, e);
        }
        handlers::tell_grab(h, how, e);
    }

    fn pinch(&self, h: &Obj, e: &Pinch) -> bool {
        let p = pinching(h);
        if matches!(e.phase, TouchPhase::End | TouchPhase::Cancel) {
            if !h.flag(handler::ACTIVE) {
                return false;
            }
            put_point(h, multi::CENTROID, None).tell();
            p.deactivate(h);
            h.emit(pinch::UPDATED, &[]);
            return true;
        }
        if !wants_pinch(h) {
            return false;
        }
        let new = !h.flag(handler::ACTIVE);
        put_point(h, multi::CENTROID, Some(&Pointer::resting(e.scene))).tell();
        if new {
            p.activate(h, e.scene, e.scene, 0.0);
        }
        if e.phase == TouchPhase::Update {
            p.scale(h, e.scale);
            p.rotate(h, e.rotation);
            p.finish(h, e.scene);
        }
        true
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("PinchHandler", &PINCH_HANDLER)]);
}
