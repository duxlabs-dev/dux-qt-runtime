//! `MultiPointTouchArea` and its `TouchPoint`s.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, builtin::QT_OBJECT, class, qt_api};
use dux_scene::{Button, Point, Rect, Size};

use crate::devices::UNIQUE_ID;
use crate::item::{ITEM, item as i};
use crate::pointer::{Phase, Pointer};
use crate::scene::{self, Input};

class! {
    pub TOUCH_POINT "TouchPoint": QT_OBJECT, mod touch {
        props {
            POINT_ID "pointId": Ty::Int, flag::READONLY;
            UNIQUE_ID "uniqueId": Ty::Group(&UNIQUE_ID), flag::READONLY;
            PRESSED "pressed": Ty::Bool, flag::READONLY;
            X "x": Ty::Real, flag::READONLY;
            Y "y": Ty::Real, flag::READONLY;
            ELLIPSE_DIAMETERS "ellipseDiameters": Ty::Size, flag::READONLY;
            PRESSURE "pressure": Ty::Real, flag::READONLY;
            ROTATION "rotation": Ty::Real, flag::READONLY;
            VELOCITY "velocity": Ty::Vec2, flag::READONLY;
            AREA "area": Ty::Rect, flag::READONLY;
            START_X "startX": Ty::Real, flag::READONLY;
            START_Y "startY": Ty::Real, flag::READONLY;
            PREVIOUS_X "previousX": Ty::Real, flag::READONLY;
            PREVIOUS_Y "previousY": Ty::Real, flag::READONLY;
            SCENE_X "sceneX": Ty::Real, flag::READONLY;
            SCENE_Y "sceneY": Ty::Real, flag::READONLY;
        }
    }
}

class! {
    pub GESTURE_EVENT "GestureEvent": QT_OBJECT, mod gesture {
        kind: Kind::Abstract("GestureEvent is only available in the context of handling the gestureStarted signal from MultiPointTouchArea.");
        state: |_| Rc::new(Grabbed::default());
        props {
            TOUCH_POINTS "touchPoints": Ty::Var, flag::READONLY | flag::CONSTANT | flag::FINAL;
            DRAG_THRESHOLD "dragThreshold": Ty::Real, flag::READONLY | flag::CONSTANT | flag::FINAL;
        }
        methods {
            "grab" => |g, _| { grabbed(g).set(true); Ok(Value::Undefined) };
        }
    }
}

class! {
    pub TOUCH_AREA "MultiPointTouchArea": ITEM, mod area {
        state: |_| Rc::new(Touches::default());
        props {
            TOUCH_POINTS "touchPoints": Ty::List("TouchPoint");
            MINIMUM_TOUCH_POINTS "minimumTouchPoints": Ty::Int;
            MAXIMUM_TOUCH_POINTS "maximumTouchPoints": Ty::Int => Def::Num(2_147_483_647.0);
            MOUSE_ENABLED "mouseEnabled": Ty::Bool => Def::Bool(true);
        }
        signals {
            PRESSED "pressed"("touchPoints");
            UPDATED "updated"("touchPoints");
            RELEASED "released"("touchPoints");
            CANCELED "canceled"("touchPoints");
            GESTURE_STARTED "gestureStarted"("gesture");
            TOUCH_UPDATED "touchUpdated"("touchPoints");
        }
    }
}

/// A handler asked for the points.
#[derive(Default)]
struct Grabbed(Cell<bool>);
impl Native for Grabbed {}

fn grabbed(g: &Obj) -> &Cell<bool> {
    &g.state::<Grabbed>().expect("it is a gesture").0
}

struct Finger {
    e: Pointer,
    /// None while there are too few fingers, or too many.
    shown: Option<Obj>,
}

#[derive(Default)]
struct Touches {
    fingers: RefCell<Vec<Finger>>,
    /// A handler of `gestureStarted` keeps the points.
    grabbed: Cell<bool>,
}

struct Area;

fn state(o: &Obj) -> &Touches {
    o.state().expect("only touch areas have fingers")
}

impl Native for Touches {
    fn begin(&self, o: &Obj) {
        scene::set_input(o, &Area);
        scene::set_touch(o, true);
        scene::set_buttons(o, Button::LEFT.0);
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == area::MOUSE_ENABLED {
            scene::set_buttons(o, if o.flag(slot) { Button::LEFT.0 } else { 0 });
        }
    }
}

impl Touches {
    /// One of the declared points that is free, or a new one.
    fn point(&self, o: &Obj) -> Obj {
        let declared = o.objects(area::TOUCH_POINTS);
        let used = |p: &Obj| self.fingers.borrow().iter().any(|f| f.shown.as_ref() == Some(p));
        declared.into_iter().find(|p| !used(p)).unwrap_or_else(|| {
            let p = Obj::of(o.engine(), &TOUCH_POINT);
            p.set_lasting(true);
            p
        })
    }

    fn shown(&self) -> Vec<Obj> {
        self.fingers.borrow().iter().filter_map(|f| f.shown.clone()).collect()
    }

    /// Takes in what changed. `false` when nothing did, or it was here with another finger.
    fn note(&self, o: &Obj, e: &Pointer) -> bool {
        let Some(s) = scene::of(o).filter(|_| e.is_touch()) else { return self.note_one(e) };
        let new = s.fingers_of(o, e).into_iter().filter(|p| p.frame == e.frame);
        new.filter(|p| self.note_one(p)).count() > 0
    }

    fn note_one(&self, e: &Pointer) -> bool {
        let mut fingers = self.fingers.borrow_mut();
        let Some(f) = fingers.iter_mut().find(|f| f.e.id == e.id) else {
            if e.phase == Phase::Press {
                fingers.push(Finger { e: e.clone(), shown: None });
                fingers.sort_by_key(|f| f.e.id);
            }
            return e.phase == Phase::Press;
        };
        let before = std::mem::replace(&mut f.e, e.clone());
        if e.is_touch() && before.frame == e.frame {
            return false;
        }
        e.phase != Phase::Move || e.scene != e.last
    }

    fn handle(&self, o: &Obj, e: &Pointer) {
        if !self.note(o, e) {
            return;
        }
        let changed = |f: &Pointer| !e.is_touch() || f.frame == e.frame;
        let count = self.fingers.borrow().len() as f64;
        let counts = count >= o.num(area::MINIMUM_TOUCH_POINTS) && count <= o.num(area::MAXIMUM_TOUCH_POINTS);
        let (mut released, mut updated, mut pressed) = (Vec::new(), Vec::new(), Vec::new());
        let all: Vec<(Pointer, Option<Obj>)> =
            self.fingers.borrow().iter().map(|f| (f.e.clone(), f.shown.clone())).collect();
        for (f, shown) in all {
            let ends = f.phase == Phase::Release;
            match shown {
                Some(p) => {
                    if changed(&f) {
                        follow(o, &p, &f);
                    }
                    if ends {
                        p.set(touch::PRESSED, false);
                        released.push(p);
                    } else {
                        updated.push(p);
                    }
                }
                None if counts && !ends => {
                    let p = self.point(o);
                    self.show(f.id, &p);
                    start(o, &p, &f);
                    pressed.push(p);
                }
                None => {}
            }
        }
        self.fingers.borrow_mut().retain(|f| f.e.phase != Phase::Release);
        if counts {
            self.offer_gesture(o);
            for (signal, points) in [(area::RELEASED, &released), (area::UPDATED, &updated), (area::PRESSED, &pressed)]
            {
                if !points.is_empty() {
                    tell(o, signal, points);
                }
            }
            if !(released.is_empty() && updated.is_empty() && pressed.is_empty()) {
                tell(o, area::TOUCH_UPDATED, &self.shown());
            }
        }
        released.iter().for_each(|p| p.set_lasting(false));
        if self.fingers.borrow().is_empty() {
            self.end(o);
        }
    }

    fn show(&self, id: u64, p: &Obj) {
        if let Some(f) = self.fingers.borrow_mut().iter_mut().find(|f| f.e.id == id) {
            f.shown = Some(p.clone());
        }
    }

    fn offer_gesture(&self, o: &Obj) {
        let far = qt_api::drag_distance(o.engine());
        let over = |e: &Pointer| (e.scene.x - e.press.x).abs() > far || (e.scene.y - e.press.y).abs() > far;
        if self.grabbed.get() || !self.fingers.borrow().iter().any(|f| f.shown.is_some() && over(&f.e)) {
            return;
        }
        let g = Obj::of(o.engine(), &GESTURE_EVENT);
        g.set_quiet(gesture::TOUCH_POINTS, array(o, &self.shown()));
        g.set_quiet(gesture::DRAG_THRESHOLD, far);
        o.emit(area::GESTURE_STARTED, &[Value::Object(g.clone())]);
        if grabbed(&g).get() {
            self.grabbed.set(true);
            scene::set_keeps_grab(o, true);
        }
    }

    fn end(&self, o: &Obj) {
        self.grabbed.set(false);
        scene::set_keeps_grab(o, false);
    }

    fn cancel(&self, o: &Obj) {
        let shown = self.shown();
        self.fingers.borrow_mut().clear();
        self.end(o);
        if shown.is_empty() {
            return;
        }
        shown.iter().for_each(|p| p.set(touch::PRESSED, false));
        tell(o, area::CANCELED, &shown);
        tell(o, area::TOUCH_UPDATED, &[]);
        shown.iter().for_each(|p| p.set_lasting(false));
    }
}

fn array(o: &Obj, points: &[Obj]) -> Value {
    let points: Vec<Value> = points.iter().cloned().map(Value::Object).collect();
    o.engine().js().array(&points)
}

fn tell(o: &Obj, signal: SigId, points: &[Obj]) {
    if o.is_listened(signal) {
        o.emit(signal, &[array(o, points)]);
    }
}

fn start(o: &Obj, p: &Obj, e: &Pointer) {
    let at = e.at(o);
    p.set(touch::POINT_ID, e.number() as f64);
    p.set(touch::START_X, at.x);
    p.set(touch::START_Y, at.y);
    p.set(touch::PREVIOUS_X, at.x);
    p.set(touch::PREVIOUS_Y, at.y);
    place(p, at, e);
    p.set(touch::VELOCITY, Value::Vec2([0.0; 2]));
    p.set(touch::PRESSED, true);
}

fn follow(o: &Obj, p: &Obj, e: &Pointer) {
    let at = e.at(o);
    if at != Point::new(p.num(touch::X), p.num(touch::Y)) || !e.is_touch() {
        p.set(touch::PREVIOUS_X, p.num(touch::X));
        p.set(touch::PREVIOUS_Y, p.num(touch::Y));
        p.set(touch::VELOCITY, Value::Vec2([e.velocity.x as f32, e.velocity.y as f32]));
    }
    place(p, at, e);
}

fn place(p: &Obj, at: Point, e: &Pointer) {
    p.set(touch::X, at.x);
    p.set(touch::Y, at.y);
    p.set(touch::ELLIPSE_DIAMETERS, Value::Size(Size::default()));
    p.set(touch::AREA, Value::rect(Rect::new(at.x, at.y, 0.0, 0.0)));
    p.set(touch::SCENE_X, e.scene.x);
    p.set(touch::SCENE_Y, e.scene.y);
    p.set(touch::PRESSURE, if e.is_touch() { e.pressure } else { 1.0 });
}

impl Input for Area {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        self.touch(o, e)
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        self.touch(o, e);
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        self.touch(o, e);
    }

    fn canceled(&self, o: &Obj) {
        state(o).cancel(o);
    }

    fn touch(&self, o: &Obj, e: &Pointer) -> bool {
        if !o.flag(i::ENABLED) && e.phase == Phase::Press {
            return false;
        }
        state(o).handle(o, e);
        true
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("MultiPointTouchArea", &TOUCH_AREA), ("TouchPoint", &TOUCH_POINT)]);
}
