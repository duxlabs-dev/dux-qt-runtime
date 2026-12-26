//! Handlers of one point: `TapHandler`, `HoverHandler` and `PointHandler`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_scene::Point;

use crate::clock::{self, Subscription};
use crate::handlers::{self, SINGLE_POINT, follows, handler, put_point, scene_of, single, take, wants};
use crate::pointer::{self, Grab, Handling, Hover, Phase, Pointer};

const DRAG_THRESHOLD: u32 = 0;
const RELEASE_WITHIN_BOUNDS: u32 = 2;
/// Two taps further apart aren't a double tap.
const NEAR: f64 = 5.0;

class! {
    pub TAP_HANDLER "TapHandler": SINGLE_POINT, mod tap {
        state: |_| Rc::new(Taps::default());
        props {
            PRESSED "pressed": Ty::Bool, flag::READONLY;
            TAP_COUNT "tapCount": Ty::Int, flag::READONLY;
            TIME_HELD "timeHeld": Ty::Real, flag::READONLY => Def::Num(-1.0);
            LONG_PRESS_THRESHOLD "longPressThreshold": Ty::Real, flag::RESET => Def::Num(0.8);
            GESTURE_POLICY "gesturePolicy": Ty::Enum("GesturePolicy");
            EXCLUSIVE_SIGNALS "exclusiveSignals": Ty::Enum("ExclusiveSignal");
        }
        signals {
            TAPPED "tapped"("eventPoint", "button");
            SINGLE_TAPPED "singleTapped"("eventPoint", "button");
            DOUBLE_TAPPED "doubleTapped"("eventPoint", "button");
            LONG_PRESSED "longPressed";
        }
        enums {
            "GesturePolicy" { DragThreshold = 0, WithinBounds = 1, ReleaseWithinBounds = 2, DragWithinBounds = 3 }
            "ExclusiveSignal" { NotExclusive = 0, SingleTap = 1, DoubleTap = 2 }
        }
    }
}

class! {
    pub HOVER_HANDLER "HoverHandler": SINGLE_POINT, mod hover {
        state: |_| Rc::new(Hovers);
        props {
            HOVERED "hovered": Ty::Bool, flag::READONLY;
            BLOCKING "blocking": Ty::Bool;
        }
    }
}

class! {
    pub POINT_HANDLER "PointHandler": SINGLE_POINT, mod follow {
        state: |_| Rc::new(Points::default());
        props {
            TRANSLATION "translation": Ty::Vec2, flag::READONLY;
        }
    }
}

#[derive(Default)]
struct Taps {
    press: RefCell<Option<Pointer>>,
    long: Cell<Option<u64>>,
    /// It was a long press: the release is no tap.
    held: Cell<bool>,
    last: Cell<Option<(u64, Point)>>,
    count: Cell<u32>,
    /// A single tap waits to see whether another comes.
    waiting: Cell<Option<u64>>,
    clock: RefCell<Option<Subscription>>,
}

fn taps(h: &Obj) -> &Taps {
    h.state().expect("only tap handlers count taps")
}

struct Tap;

impl Native for Taps {
    dux_engine::renew!();

    fn filter(&self, _: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot != tap::LONG_PRESS_THRESHOLD {
            return Some(value);
        }
        // Qt stores signed milliseconds. Negative means use the default.
        let seconds = value.number();
        let ms = if seconds < 0. { 800 } else { (seconds * 1000.).round() as i32 };
        Some((f64::from(ms) / 1000.).into())
    }

    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Tap);
    }

    fn reset(&self, h: &Obj, slot: Slot) -> bool {
        if slot != tap::LONG_PRESS_THRESHOLD {
            return false;
        }
        h.set(slot, 0.8);
        true
    }

    fn leaving(&self, h: &Obj) {
        for id in [self.long.take(), self.waiting.take()].into_iter().flatten() {
            h.engine().cancel(id);
        }
        self.clock.take();
    }
}

impl Taps {
    fn begin_press(&self, h: &Obj, e: &Pointer) {
        *self.press.borrow_mut() = Some(e.clone());
        self.held.set(false);
        h.set(tap::PRESSED, true);
        let threshold = h.num(tap::LONG_PRESS_THRESHOLD);
        let me = h.downgrade();
        if threshold > 0.0 {
            let after = Duration::from_millis((threshold * 1000.).round() as i32 as u64);
            let id = h.engine().after(after, move || {
                if let Some(h) = me.upgrade().filter(|h| !h.is_destroyed()) {
                    taps(&h).long.set(None);
                    taps(&h).held.set(true);
                    h.emit(tap::LONG_PRESSED, &[]);
                }
            });
            self.long.set(Some(id));
        }
        h.set(tap::TIME_HELD, 0.0);
        let (me, began) = (h.downgrade(), clock::now(h.engine()));
        let frames = clock::subscribe(h.engine(), move |now| {
            if let Some(h) = me.upgrade() {
                h.set(tap::TIME_HELD, now.saturating_duration_since(began).as_secs_f64());
            }
        });
        *self.clock.borrow_mut() = Some(frames);
    }

    fn end_press(&self, h: &Obj) {
        if let Some(id) = self.long.take() {
            h.engine().cancel(id);
        }
        self.clock.take();
        self.press.take();
        h.set(tap::TIME_HELD, -1.0);
        h.set(tap::PRESSED, false);
    }

    fn give_up(&self, h: &Obj, e: &Pointer) {
        if self.press.borrow().is_none() {
            return;
        }
        self.end_press(h);
        // A passive grab lasts until the release.
        if let Some(s) = scene_of(h).filter(|s| !s.is_passive_grabber(e.id, h)) {
            s.ungrab(e.id, h);
        }
        handlers::tell_canceled(h, e);
        put_point(h, single::POINT, None).tell();
    }

    /// Another finger joins the one that pressed it.
    fn crowded(&self, h: &Obj) {
        let press = self.press.borrow().clone();
        let Some((s, e)) = scene_of(h).zip(press) else { return };
        let passive = s.is_passive_grabber(e.id, h);
        if passive {
            self.press.take();
        }
        s.ungrab(e.id, h);
        if passive {
            handlers::tell_canceled(h, &e);
            handlers::tell_grab(h, Grab::CancelPassive, &e);
        } else {
            self.tapped(h, &e);
        }
        self.end_press(h);
        handlers::tell_canceled(h, &e);
        if !passive {
            handlers::tell_grab(h, Grab::Cancel, &e);
        }
        put_point(h, single::POINT, None).tell();
    }

    fn tapped(&self, h: &Obj, e: &Pointer) {
        let interval = pointer::double_click_ms(h.engine());
        let again = self.last.get().is_some_and(|(ms, at)| {
            e.time_ms.saturating_sub(ms) < interval
                && (at.x - e.scene.x).abs() < NEAR
                && (at.y - e.scene.y).abs() < NEAR
        });
        let count = if again { self.count.get() + 1 } else { 1 };
        self.count.set(count);
        self.last.set(Some((e.time_ms, e.scene)));
        let button = if e.is_touch() { 0 } else { e.button };
        let args = [Value::Object(crate::devices::event_point(h, e)), Value::Number(f64::from(button))];
        h.set_quiet(tap::TAP_COUNT, f64::from(count));
        h.emit(tap::TAPPED, &args);
        h.announce(tap::TAP_COUNT);
        if let Some(id) = self.waiting.take() {
            h.engine().cancel(id);
        }
        let both = h.num(tap::EXCLUSIVE_SIGNALS) as u32 == 3;
        match count {
            1 if both => {
                let me = h.downgrade();
                let id = h.engine().after(Duration::from_millis(interval), move || {
                    if let Some(h) = me.upgrade().filter(|h| !h.is_destroyed()) {
                        taps(&h).waiting.set(None);
                        taps(&h).count.set(0);
                        h.set_quiet(tap::TAP_COUNT, 0.0);
                        h.emit(tap::SINGLE_TAPPED, &args);
                    }
                });
                self.waiting.set(Some(id));
            }
            1 => h.emit(tap::SINGLE_TAPPED, &args),
            2 => h.emit(tap::DOUBLE_TAPPED, &args),
            _ => {}
        }
    }
}

impl Handling for Tap {
    fn hides_press(&self) -> bool {
        true
    }

    fn pointer(&self, h: &Obj, e: &Pointer) {
        let t = taps(h);
        let policy = h.num(tap::GESTURE_POLICY) as u32;
        let press = t.press.borrow().as_ref().map(|p| (p.id, p.button));
        let earlier = || t.press.borrow().as_ref().is_some_and(|p| p.frame != e.frame);
        if e.phase == Phase::Press {
            let Some(s) = scene_of(h) else { return };
            if press.is_some_and(|(id, _)| id != e.id) && earlier() && wants(h, e) {
                return t.crowded(h);
            }
            if press.is_some() || s.grabber(e.id).is_some() || !wants(h, e) {
                return;
            }
            let point = put_point(h, single::POINT, Some(e));
            if policy == DRAG_THRESHOLD {
                s.grab_passive(e.id, h);
            } else if !take(h, e.id) {
                return;
            }
            t.begin_press(h, e);
            point.tell();
            return;
        }
        let Some((_, button)) = press.filter(|(id, _)| *id == e.id) else { return };
        let far = |a: f64, b: f64| (a - b).abs() > h.num(handler::DRAG_THRESHOLD);
        let lost = match policy {
            DRAG_THRESHOLD => far(e.scene.x, e.press.x) || far(e.scene.y, e.press.y),
            RELEASE_WITHIN_BOUNDS => e.phase == Phase::Release && !handlers::has_room(h, e),
            _ => !handlers::has_room(h, e),
        };
        let point = put_point(h, single::POINT, Some(e));
        if lost {
            return t.give_up(h, e);
        }
        point.tell();
        if e.phase == Phase::Move || !e.is_touch() && e.button != button {
            return;
        }
        if !t.held.get() {
            t.tapped(h, e);
        }
        if !h.is_destroyed() {
            t.end_press(h);
        }
    }

    fn grab_changed(&self, h: &Obj, how: Grab, e: &Pointer) {
        match how {
            Grab::Exclusive => h.set(handler::ACTIVE, true),
            Grab::Ungrab | Grab::Cancel => h.set(handler::ACTIVE, false),
            _ => {}
        }
        if how == Grab::Cancel {
            handlers::tell_canceled(h, e);
        }
        handlers::tell_grab(h, how, e);
        if matches!(how, Grab::Cancel | Grab::CancelPassive) {
            taps(h).give_up(h, e);
        } else if matches!(how, Grab::Ungrab | Grab::UngrabPassive) && taps(h).press.borrow().is_none() {
            put_point(h, single::POINT, None).tell();
        }
    }
}

struct Hovers;

impl Native for Hovers {
    fn renew(&mut self) -> bool {
        true
    }

    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Hovers);
        h.set_quiet(handlers::device_handler::ACCEPTED_BUTTONS, 0.0);
    }

    fn changed(&self, h: &Obj, slot: Slot, _: &Value) {
        if slot == hover::BLOCKING
            && let Some(s) = scene_of(h)
        {
            s.look_again();
        }
    }
}

impl Handling for Hovers {
    fn pointer(&self, h: &Obj, e: &Pointer) {
        let Some(s) = scene_of(h).filter(|_| e.is_touch() && e.phase == Phase::Press && follows(h, e)) else { return };
        s.touch_over(e.id, h);
        self.hover(h, e, Hover::Enter);
    }

    fn hovers(&self, h: &Obj) -> Option<bool> {
        h.flag(handler::ENABLED).then(|| h.flag(hover::BLOCKING))
    }

    fn hover(&self, h: &Obj, e: &Pointer, how: Hover) {
        if how == Hover::Leave {
            return h.set(hover::HOVERED, false);
        }
        let on = follows(h, e);
        let point = put_point(h, single::POINT, Some(e));
        h.set(hover::HOVERED, on);
        if on && how == Hover::Enter {
            return point.announce();
        }
        point.tell();
    }
}

/// The point it follows.
#[derive(Default)]
struct Points(Cell<Option<u64>>);

struct Following;

impl Native for Points {
    dux_engine::renew!();

    fn begin(&self, h: &Obj) {
        handlers::set_kind(h, &Following);
    }
}

fn points(h: &Obj) -> &Points {
    h.state().expect("only point handlers follow points")
}

fn stop_following(h: &Obj, e: &Pointer) {
    if points(h).0.take().is_none() {
        return;
    }
    let _ = put_point(h, single::POINT, Some(e));
    h.set(handler::ACTIVE, false);
    h.announce(follow::TRANSLATION);
    put_point(h, single::POINT, None).tell();
}

impl Handling for Following {
    fn pointer(&self, h: &Obj, e: &Pointer) {
        let state = points(h);
        if e.phase == Phase::Press {
            let Some(s) = scene_of(h) else { return };
            if state.0.get().is_some() || s.grabber(e.id).is_some() || !wants(h, e) {
                return;
            }
            state.0.set(Some(e.id));
            s.grab_passive(e.id, h);
        } else if state.0.get() != Some(e.id) {
            return;
        }
        if e.phase == Phase::Release && e.buttons == 0 {
            return stop_following(h, e);
        }
        let point = put_point(h, single::POINT, Some(e));
        h.set_quiet(follow::TRANSLATION, Value::Vec2([(e.scene.x - e.press.x) as f32, (e.scene.y - e.press.y) as f32]));
        h.set(handler::ACTIVE, true);
        h.announce(follow::TRANSLATION);
        point.tell();
    }

    fn grab_changed(&self, h: &Obj, how: Grab, e: &Pointer) {
        handlers::tell_grab(h, how, e);
        if how == Grab::CancelPassive {
            stop_following(h, e);
            handlers::tell_canceled(h, e);
        }
    }
}

pub(crate) fn register(e: &Engine) {
    let all = [("TapHandler", &TAP_HANDLER), ("HoverHandler", &HOVER_HANDLER), ("PointHandler", &POINT_HANDLER)];
    e.register("QtQuick", &[], &all);
}
