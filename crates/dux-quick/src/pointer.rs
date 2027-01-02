//! Presses, moves, hovering and wheels: which items and handlers get them, and who keeps a point once it is pressed.

use std::cell::{Cell, RefCell};

use dux_engine::{Obj, WeakObj};
use dux_scene::{CursorShape, InputEvent, Point, ScrollPhase, TouchPhase};
use smallvec::SmallVec;

use crate::focus;
use crate::item::{self, is_item, item as i, parent_item};
use crate::reach;
use crate::scene::{self, Input, Scene, input, station};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Press,
    Move,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Enter,
    Move,
    Leave,
}

/// `PointerDevice.GrabTransition` by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Passive = 1,
    UngrabPassive = 2,
    CancelPassive = 3,
    Exclusive = 0x10,
    Ungrab = 0x20,
    Cancel = 0x30,
}

/// The mouse, or one finger, at one time. Points are in the scene's coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    /// 0 for the mouse.
    pub id: u64,
    pub phase: Phase,
    pub scene: Point,
    pub last: Point,
    pub press: Point,
    pub press_ms: u64,
    pub last_ms: u64,
    /// In pixels a second, smoothed.
    pub velocity: Point,
    /// The one that changed.
    pub button: u32,
    pub buttons: u32,
    /// The press makes a double click with the last one.
    #[cfg(feature = "native")]
    pub is_second: bool,
    pub modifiers: u32,
    pub pressure: f64,
    pub time_ms: u64,
    /// Which frame of the touch screen changed it last.
    pub frame: u64,
}

impl Pointer {
    fn new(id: u64) -> Self {
        Self {
            id,
            phase: Phase::Move,
            scene: Point::default(),
            last: Point::default(),
            press: Point::default(),
            press_ms: 0,
            last_ms: 0,
            velocity: Point::default(),
            button: 0,
            buttons: 0,
            #[cfg(feature = "native")]
            is_second: false,
            modifiers: 0,
            pressure: 0.0,
            time_ms: 0,
            frame: 0,
        }
    }

    /// Of no finger in particular.
    pub(crate) fn resting(scene: Point) -> Self {
        Self { scene, ..Self::new(0) }
    }

    pub fn is_touch(&self) -> bool {
        self.id != 0
    }

    /// Its number as QML code sees it.
    pub fn number(&self) -> u64 {
        self.id.saturating_sub(1)
    }

    /// Where it is for an item.
    pub fn at(&self, o: &Obj) -> Point {
        to_local(o, self.scene)
    }

    fn step(&mut self, phase: Phase, pos: Point, time_ms: u64) {
        let ms = time_ms.saturating_sub(self.time_ms) as f64;
        (self.last, self.last_ms) = (self.scene, self.time_ms);
        if phase == Phase::Press {
            (self.last, self.press) = (pos, pos);
            (self.last_ms, self.press_ms) = (time_ms, time_ms);
        }
        if ms > 0.0 {
            let smooth = |v: f64, by: f64| v + (by * 1000.0 / ms - v) * VELOCITY_WEIGHT;
            // Of a finger Qt forgets how fast it was, which makes it seem slower than it is.
            let v = if self.is_touch() { Point::default() } else { self.velocity };
            self.velocity = Point::new(smooth(v.x, pos.x - self.last.x), smooth(v.y, pos.y - self.last.y));
        }
        (self.phase, self.scene, self.time_ms) = (phase, pos, time_ms);
    }
}

pub fn to_local(o: &Obj, p: Point) -> Point {
    item::to_scene(o).inverse().map_or(p, |m| m.map(p))
}
/// The item at the top of the scene, which can be moved like any other, and where the point is in it.
pub(crate) fn top(s: &Scene, p: Point) -> (&Obj, Point) {
    (s.content(), to_local(s.content(), p))
}

#[derive(Clone, Debug)]
pub struct Wheel {
    pub(crate) scrolled: Cell<bool>,
    pub scene: Point,
    pub angle: Point,
    pub pixels: Option<Point>,
    pub inverted: bool,
    pub phase: ScrollPhase,
    pub buttons: u32,
    pub modifiers: u32,
    pub time_ms: u64,
}

impl Wheel {
    pub fn scrolled(&self) -> bool {
        self.scrolled.get()
    }

    /// Whether fingers scroll. On Wayland a wheel's notch has pixels as well.
    pub fn is_gesture(&self) -> bool {
        self.phase != ScrollPhase::None || cfg!(not(target_os = "linux")) && self.pixels.is_some()
    }
}

/// A trackpad's pinch.
#[derive(Clone, Debug)]
pub struct Pinch {
    pub phase: TouchPhase,
    pub scene: Point,
    pub scale: f64,
    pub rotation: f64,
}

/// What a pointer handler does, for the item it belongs to.
#[allow(unused_variables)]
pub trait Handling {
    /// How far around its item it reaches.
    fn margin(&self, h: &Obj) -> f64 {
        h.num(crate::handlers::handler::MARGIN)
    }
    /// Points pressed over the item, and those it has a grab of.
    fn pointer(&self, h: &Obj, e: &Pointer) {}
    fn grab_changed(&self, h: &Obj, how: Grab, e: &Pointer) {}
    /// Whether the items behind don't get a press of the mouse that it follows.
    fn hides_press(&self) -> bool {
        false
    }
    /// Whether it follows the hovering mouse, and keeps it from the items around its own.
    fn hovers(&self, h: &Obj) -> Option<bool> {
        None
    }
    fn hover(&self, h: &Obj, e: &Pointer, how: Hover) {}
    fn wheel(&self, h: &Obj, e: &Wheel) -> bool {
        false
    }
    fn pinch(&self, h: &Obj, e: &Pinch) -> bool {
        false
    }
    fn cursor(&self, h: &Obj) -> Option<CursorShape> {
        crate::handlers::cursor(h)
    }
}

/// Of a scene.
#[derive(Default)]
pub struct State {
    points: RefCell<Vec<Held>>,
    /// Items and handlers the mouse is over, the innermost first.
    hovered: RefCell<Vec<WeakObj>>,
    inside: Cell<bool>,
    /// It was, before a popup took the pointer, and nobody has told of it since.
    asleep: Cell<bool>,
    stale: Cell<bool>,
    /// The window shows again, and got nothing since.
    pub(crate) came_back: Cell<bool>,
    cursor: Cell<CursorShape>,
    /// The last press, for double clicks. `None` after one.
    clicked: Cell<Option<(u32, u64, Point)>>,
    /// The finger items without touch get as a mouse.
    as_mouse: Cell<Option<u64>>,
    /// Its last press that could begin a double click.
    tapped: Cell<Option<(u64, Point)>>,
    /// Handlers that a finger hovers over.
    touched: RefCell<Vec<(u64, WeakObj)>>,
    /// Moves of fingers, for the next frame or the next other change.
    delayed: RefCell<Vec<Finger>>,
    /// Fingers that changed, until the frame they belong to is complete.
    waiting: RefCell<Vec<Finger>>,
    frame: Cell<u64>,
}

struct Finger {
    id: u64,
    phase: TouchPhase,
    pos: Point,
    pressure: f64,
    time_ms: u64,
}

struct Held {
    e: Pointer,
    exclusive: WeakObj,
    passive: Vec<WeakObj>,
}

/// Of the latest move in the velocity: see flick_boost.
const VELOCITY_WEIGHT: f64 = 0.7;
/// How far apart the presses of a double click may be.
const DOUBLE_CLICK_DISTANCE: f64 = 5.0;
const DOUBLE_CLICK_MS: u64 = 400;

pub fn double_click_ms(e: &dux_engine::Engine) -> u64 {
    crate::host::platform(e).map_or(DOUBLE_CLICK_MS, |p| u64::from(p.double_click_ms()))
}

impl Scene {
    fn point<R>(&self, id: u64, f: impl FnOnce(&mut Held) -> R) -> Option<R> {
        self.0.pointer.points.borrow_mut().iter_mut().find(|p| p.e.id == id).map(f)
    }

    fn step(&self, id: u64, f: impl FnOnce(&mut Pointer)) -> Pointer {
        if self.point(id, |_| ()).is_none() {
            let held = Held { e: Pointer::new(id), exclusive: WeakObj::default(), passive: Vec::new() };
            self.0.pointer.points.borrow_mut().push(held);
        }
        self.point(id, |p| {
            f(&mut p.e);
            p.e.clone()
        })
        .expect("it was just added")
    }

    /// The last event of a point that is pressed.
    pub fn pressed(&self, id: u64) -> Option<Pointer> {
        self.point(id, |p| p.e.clone()).filter(|e| e.buttons != 0)
    }

    /// The points that changed together with this one, which is among them.
    pub fn together(&self, e: &Pointer) -> Vec<Pointer> {
        if !e.is_touch() {
            return vec![e.clone()];
        }
        self.fingers(|p| p.e.frame == e.frame)
    }

    /// The fingers an item has, and those it is about to get together with this one.
    pub fn fingers_of(&self, o: &Obj, with: &Pointer) -> Vec<Pointer> {
        let over = self.fingers(|p| {
            p.exclusive.is(o) || p.exclusive.upgrade().is_none() && p.e.phase == Phase::Press && p.e.frame == with.frame
        });
        over.into_iter().filter(|e| self.grabber(e.id).is_some() || item::contains(o, e.at(o))).collect()
    }

    fn next_frame(&self) -> u64 {
        let frame = self.0.pointer.frame.get() + 1;
        self.0.pointer.frame.set(frame);
        frame
    }

    fn fingers(&self, which: impl Fn(&Held) -> bool) -> Vec<Pointer> {
        let points = self.0.pointer.points.borrow();
        let mut all: Vec<Pointer> = points.iter().filter(|p| p.e.is_touch() && which(p)).map(|p| p.e.clone()).collect();
        all.sort_by_key(|e| e.id);
        all
    }

    /// The item or handler that gets a point's events.
    pub fn grabber(&self, id: u64) -> Option<Obj> {
        self.point(id, |p| p.exclusive.clone())?.upgrade()
    }

    pub fn is_passive_grabber(&self, id: u64, by: &Obj) -> bool {
        self.point(id, |p| p.passive.iter().any(|w| w.is(by))).unwrap_or(false)
    }

    /// Gives a point to an item or handler. Whoever had it hears that it is gone.
    pub fn grab(&self, id: u64, by: &Obj) {
        let Some(old) = self.point(id, |p| std::mem::replace(&mut p.exclusive, by.downgrade())) else { return };
        if old.is(by) {
            return;
        }
        mark(by);
        if let Some(old) = old.upgrade() {
            self.canceled(&old, id);
        }
        self.tell_handler(by, Grab::Exclusive, id);
    }

    /// Follows a point without keeping it from others.
    pub fn grab_passive(&self, id: u64, by: &Obj) {
        let new = self.point(id, |p| {
            let new = !p.passive.iter().any(|w| w.is(by));
            if new {
                p.passive.push(by.downgrade());
            }
            new
        });
        if new == Some(true) {
            mark(by);
            self.tell_handler(by, Grab::Passive, id);
        }
    }

    /// A finger is over a handler until it is lifted.
    pub(crate) fn touch_over(&self, id: u64, h: &Obj) {
        self.0.pointer.touched.borrow_mut().push((id, h.downgrade()));
    }

    /// The next press here is the second of a double click, however long ago the first was.
    pub fn expect_double_click(&self, button: u32) {
        let at = self.step(0, |_| ()).scene;
        self.0.pointer.clicked.set(Some((button, u64::MAX, at)));
    }

    /// Lets go of a point.
    pub fn ungrab(&self, id: u64, by: &Obj) {
        let was = self.point(id, |p| {
            let exclusive = p.exclusive.is(by);
            if exclusive {
                p.exclusive = WeakObj::default();
            }
            let n = p.passive.len();
            p.passive.retain(|w| !w.is(by));
            (exclusive, p.passive.len() != n)
        });
        let Some((exclusive, passive)) = was else { return };
        if exclusive {
            self.tell_handler(by, Grab::Ungrab, id);
        }
        if passive {
            self.tell_handler(by, Grab::UngrabPassive, id);
        }
    }

    /// Of what it had alone.
    fn release_by(&self, id: u64, by: &Obj) {
        let had = self.point(id, |p| {
            let had = p.exclusive.is(by);
            if had {
                p.exclusive = WeakObj::default();
            }
            had
        });
        if had == Some(true) {
            self.tell_handler(by, Grab::Ungrab, id);
        }
    }

    fn tell_handler(&self, h: &Obj, how: Grab, id: u64) {
        let Some(e) = self.point(id, |p| p.e.clone()) else { return };
        crate::devices::tell_grab(h, how, &e);
        if let Some(handling) = handling(h) {
            handling.grab_changed(h, how, &e);
        }
    }

    fn canceled(&self, old: &Obj, id: u64) {
        self.tell_handler(old, Grab::Cancel, id);
        if !is_item(old) {
            return;
        }
        if let Some(i) = input(old) {
            i.canceled_point(old, id);
        }
        for p in above(old) {
            if station(&p).filters.get()
                && let Some(i) = input(&p)
            {
                i.child_canceled(&p, old);
            }
        }
    }

    /// The item is hidden, disabled or `leaves`: it and what is in it lose their grabs and the hovering mouse. Only
    /// from an item that leaves are they taken from handlers too.
    pub(crate) fn let_go(&self, o: &Obj, leaves: bool) {
        // Disabling releases presses but preserves hover.
        let stays = || !leaves && o.flag(i::VISIBLE);
        // Most that are hidden never had any: the parts of a new row that don't show.
        if !item::inherits(o, item::POINTED) {
            if stays() {
                self.look_again();
            }
            return;
        }
        let under = |w: &WeakObj| w.upgrade().is_some_and(|x| owner(&x).is_some_and(|x| scene::is_within(&x, o)));
        let ids: SmallVec<[u64; 4]> = self.0.pointer.points.borrow().iter().map(|p| p.e.id).collect();
        for id in ids {
            let held = self.point(id, |p| (p.exclusive.clone(), p.passive.clone())).unwrap_or_default();
            if under(&held.0) && (leaves || held.0.upgrade().is_some_and(|x| is_item(&x))) {
                self.point(id, |p| p.exclusive = WeakObj::default());
                if let Some(old) = held.0.upgrade() {
                    self.canceled(&old, id);
                }
            }
            for h in held.1.iter().filter(|h| leaves && under(h)) {
                self.point(id, |p| p.passive.retain(|w| !w.same(h)));
                if let Some(h) = h.upgrade() {
                    self.tell_handler(&h, Grab::CancelPassive, id);
                }
            }
        }
        // What is only disabled stays hovered until the mouse goes.
        if stays() {
            return self.look_again();
        }
        let gone: Vec<WeakObj> = self.0.pointer.hovered.borrow().iter().filter(|w| under(w)).cloned().collect();
        if gone.is_empty() {
            return;
        }
        self.0.pointer.hovered.borrow_mut().retain(|w| !gone.iter().any(|g| g.same(w)));
        let e = self.step(0, |_| ());
        gone.iter().filter_map(WeakObj::upgrade).for_each(|o| hover_one(&o, &e, Hover::Leave));
        self.look_again();
    }

    /// Something else took the mouse with its buttons down, as a drag across the desktop does.
    pub(crate) fn lose_mouse(&self) {
        self.0.pointer.clicked.set(None);
        self.point(0, |p| (p.e.buttons, p.e.button) = (0, 0));
        cancel(self, 0);
    }

    /// A handler goes, or takes no part any more.
    pub(crate) fn dismiss(&self, h: &Obj) {
        let ids: Vec<u64> = self.0.pointer.points.borrow().iter().map(|p| p.e.id).collect();
        ids.into_iter().for_each(|id| self.ungrab(id, h));
        let hovered = self.0.pointer.hovered.borrow().iter().any(|w| w.is(h));
        if hovered {
            self.0.pointer.hovered.borrow_mut().retain(|w| !w.is(h));
            let e = self.step(0, |_| ());
            hover_one(h, &e, Hover::Leave);
        }
    }

    /// What is under the pointer may be something else now: finds out at the next frame.
    pub fn look_again(&self) {
        self.0.pointer.stale.set(true);
        if self.0.pointer.inside.get() {
            self.client().request_frame();
        }
    }

    /// Before a frame: items may have moved under a pointer that rests.
    pub(crate) fn look(&self) {
        flush_moves(self);
        let s = &self.0.pointer;
        if self.grabbed() {
            return;
        }
        if !s.stale.replace(false) && !self.is_dirty() || !s.inside.get() {
            return;
        }
        let e = self.step(0, |_| ());
        // Only an item that has the mouse keeps what is hovered, a handler doesn't.
        if !self.grabber(0).is_some_and(|by| item::is_item(&by)) {
            hover(self, &e);
        }
        update_cursor(self, e.scene);
    }

    /// A popup has the mouse, and some compositors only say so when it moves.
    pub(crate) fn fall_asleep(&self) {
        let e = self.step(0, |_| ());
        if e.buttons == 0 {
            self.0.pointer.asleep.set(self.0.pointer.inside.replace(false));
            leave(self, &e, &[]);
        }
    }

    /// The popup is gone. `look` for what is under a mouse that rests, or wait until it moves.
    pub(crate) fn wake(&self, look: bool) {
        if self.0.pointer.asleep.replace(false) && look {
            self.0.pointer.inside.set(true);
        }
        self.look_again();
    }

    /// A hidden window has no pointer until one enters it again.
    pub(crate) fn forget_pointer(&self) {
        self.0.pointer.asleep.set(false);
        if self.0.pointer.inside.replace(false) {
            leave(self, &self.step(0, |_| ()), &[]);
        }
    }

    /// Of what was down when the window went, nobody may have said that it was let go: an item that still had the mouse
    /// would get the next press wherever that is.
    fn forget_presses(&self) {
        let state = &self.0.pointer;
        if self.pressed(0).is_some() {
            deliver(self, &InputEvent::PointerCancel);
        }
        state.delayed.take();
        let gone = |e: Pointer| Finger {
            id: e.id,
            phase: TouchPhase::Cancel,
            pos: e.scene,
            pressure: 0.0,
            time_ms: e.time_ms,
        };
        let down: Vec<Finger> = self.fingers(|_| true).into_iter().map(gone).collect();
        let was_touched = !down.is_empty();
        state.waiting.replace(down);
        if was_touched {
            touch(self);
        }
    }

    /// Where the mouse is, while it is over the surface.
    pub fn pointer(&self) -> Option<Point> {
        self.0.pointer.inside.get().then(|| self.step(0, |_| ()).scene)
    }

    /// Presses a point again for the items under it but `not`, which held the press back.
    pub fn replay_press(&self, id: u64, not: &Obj) {
        // It was in the window before that went.
        if self.0.pointer.came_back.get() {
            return;
        }
        let frame = self.next_frame();
        let Some((e, now)) = self.point(id, |p| {
            let now = p.e.scene;
            p.exclusive = WeakObj::default();
            (p.e.phase, p.e.scene, p.e.frame) = (Phase::Press, p.e.press, frame);
            (p.e.clone(), now)
        }) else {
            return;
        };
        press(self, &[e], std::slice::from_ref(not));
        self.point(id, |p| p.e.scene = now);
    }
}

impl Scene {
    /// Gives an event to whoever has the point by now.
    pub(crate) fn pass_on(&self, e: &Pointer) {
        follow(self, e);
    }
}

/// The item something belongs to: itself, or a handler's.
pub(crate) fn owner(o: &Obj) -> Option<Obj> {
    if is_item(o) { Some(o.clone()) } else { crate::handlers::item_of(o) }
}

/// Notes that an item or handler gets a point or is hovered, for [`Scene::let_go`].
fn mark(by: &Obj) {
    item::mark_path(owner(by), item::POINTED)
}

fn handling(h: &Obj) -> Option<&'static dyn Handling> {
    if is_item(h) || h.is_destroyed() { None } else { crate::handlers::handling(h) }
}

fn handlers(o: &Obj) -> Vec<(Obj, &'static dyn Handling)> {
    // The last one declared hears first.
    station(o).handlers.borrow().iter().rev().filter_map(|(h, f)| Some((h.upgrade()?, *f))).collect()
}

fn above(o: &Obj) -> impl Iterator<Item = Obj> + use<> {
    std::iter::successors(parent_item(o), parent_item)
}

fn usable(o: &Obj) -> bool {
    !o.is_destroyed() && o.flag(i::VISIBLE) && o.flag(i::ENABLED)
}

pub(crate) fn deliver(s: &Scene, e: &InputEvent) -> bool {
    let state = &s.0.pointer;
    // Not as it came back: a handler of that could hide it in the middle of being shown.
    if state.came_back.replace(false) {
        s.forget_presses();
    }
    match e {
        InputEvent::PointerMove { pos, modifiers, time_ms } => {
            state.inside.set(true);
            let e = s.step(0, |p| {
                p.step(Phase::Move, *pos, *time_ms);
                (p.button, p.modifiers) = (0, modifiers.0);
            });
            let hovers = (e.buttons == 0 || s.grabber(0).is_none()) && hover(s, &e);
            let used = if e.buttons == 0 { hovers } else { follow(s, &e) };
            update_cursor(s, *pos);
            used
        }
        InputEvent::PointerPress { pos, button, modifiers, time_ms } => {
            state.inside.set(true);
            let first = s.step(0, |_| ()).buttons == 0;
            let e = s.step(0, |p| {
                if first {
                    p.step(Phase::Press, *pos, *time_ms);
                } else {
                    (p.phase, p.scene, p.time_ms) = (Phase::Press, *pos, *time_ms);
                }
                (p.button, p.modifiers) = (button.0, modifiers.0);
                p.buttons |= button.0;
                p.pressure = 1.0;
            });
            let double = is_double(s, &e);
            #[cfg(feature = "native")]
            let e = Pointer { is_second: double, ..e };
            let used = press_mouse(s, &e, false);
            if double { press_mouse(s, &e, true) || used } else { used }
        }
        InputEvent::PointerRelease { pos, button, modifiers, time_ms } => {
            let e = s.step(0, |p| {
                p.step(Phase::Release, *pos, *time_ms);
                (p.button, p.modifiers) = (button.0, modifiers.0);
                p.buttons &= !button.0;
                p.pressure = f64::from(u8::from(p.buttons != 0));
            });
            let used = follow(s, &e);
            if e.buttons == 0 {
                end(s, 0);
            }
            used
        }
        InputEvent::PointerCancel => {
            s.step(0, |p| (p.buttons, p.pressure) = (0, 0.0));
            cancel(s, 0)
        }
        InputEvent::PointerLeave => {
            s.forget_pointer();
            false
        }
        InputEvent::Wheel { pos, angle, pixels, inverted, phase, modifiers, time_ms } => {
            let w = Wheel {
                scrolled: Cell::new(false),
                scene: *pos,
                angle: *angle,
                pixels: *pixels,
                inverted: *inverted,
                phase: *phase,
                buttons: s.step(0, |_| ()).buttons,
                modifiers: modifiers.0,
                time_ms: *time_ms,
            };
            let (top, at) = top(s, *pos);
            wheel(top, at, &w)
        }
        InputEvent::Touch { id, phase, pos, pressure, time_ms } => {
            let id = *id + 1;
            if state.waiting.borrow().iter().any(|f| f.id == id) {
                touch_frame(s);
            }
            let finger = Finger { id, phase: *phase, pos: *pos, pressure: f64::from(*pressure), time_ms: *time_ms };
            state.waiting.borrow_mut().push(finger);
            true
        }
        InputEvent::TouchFrame => touch_frame(s),
        InputEvent::Pinch { phase, pos, scale, rotation, .. } => {
            let p = Pinch { phase: *phase, scene: *pos, scale: *scale, rotation: *rotation };
            let (top, at) = top(s, *pos);
            pinch(top, at, &p)
        }
        InputEvent::Key(_) | InputEvent::Ime(_) | InputEvent::Drop(_) => false,
    }
}

/// Whether a press follows one at `ms` as the second of two. Not where the clock went back, but any does after the
/// `u64::MAX` of [`Scene::expect_double_click`].
fn is_soon(s: &Scene, ms: u64, e: &Pointer) -> bool {
    ms == u64::MAX || e.time_ms.checked_sub(ms).is_some_and(|passed| passed < double_click_ms(s.engine()))
}

fn is_double(s: &Scene, e: &Pointer) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= DOUBLE_CLICK_DISTANCE;
    let last = s.0.pointer.clicked.get();
    let double = last.is_some_and(|(button, ms, at)| {
        button == e.button && is_soon(s, ms, e) && near(at.x, e.scene.x) && near(at.y, e.scene.y)
    });
    s.0.pointer.clicked.set((!double).then_some((e.button, e.time_ms, e.scene)));
    double
}

fn press_mouse(s: &Scene, e: &Pointer, double: bool) -> bool {
    // A further button, or the second half of a double click, is for whoever has the pointer.
    if let Some(o) = s.grabber(0) {
        if !is_item(&o) || !accepts(&o, e.button) {
            return true;
        }
        return input(&o).is_some_and(|i| if double { i.double_press(&o, e) } else { i.press(&o, e) });
    }
    if double {
        for o in under(s, e.scene) {
            if is_shut(&o) {
                return true;
            }
            if usable(&o) && accepts(&o, e.button) && input(&o).is_some_and(|i| i.double_press(&o, e)) {
                s.grab(0, &o);
                return true;
            }
        }
        return false;
    }
    press(s, std::slice::from_ref(e), &[])
}

/// A press on its way down through the items under it.
struct Falling<'a> {
    e: &'a Pointer,
    taken: bool,
    /// Kept from everyone below, handlers too.
    caught: bool,
    /// Kept from the items below, not from their handlers.
    hidden: bool,
    /// Items that have seen it already for one in them.
    filtered: Vec<Obj>,
}

/// Offers presses to all under them, from the topmost down. `filtered` have seen them already.
fn press(s: &Scene, all: &[Pointer], filtered: &[Obj]) -> bool {
    let mut falling: Vec<Falling> = all
        .iter()
        .map(|e| Falling { e, taken: false, caught: false, hidden: false, filtered: filtered.to_vec() })
        .collect();
    for (o, over) in under_all(s, all) {
        for n in over {
            let f = &mut falling[n];
            if !f.caught && usable(&o) {
                fall(s, &o, f);
            }
        }
    }
    falling.iter().any(|f| f.taken)
}

fn fall(s: &Scene, o: &Obj, f: &mut Falling) {
    let e = f.e;
    f.taken = f.taken || s.grabber(e.id).is_some();
    if is_shut(o) {
        (f.taken, f.caught) = (true, true);
        return;
    }
    if !f.taken && filter(o, e, &mut f.filtered) {
        (f.taken, f.caught) = (true, true);
        return;
    }
    let hidden = f.hidden;
    for (h, handling) in handlers(o) {
        if reaches(o, e.scene, handling.margin(&h)) {
            handling.pointer(&h, e);
            f.hidden |= !e.is_touch() && handling.hides_press() && s.is_passive_grabber(e.id, &h);
        }
    }
    let grabber = s.grabber(e.id);
    // Of the mouse, an item takes a press from its own handlers.
    let own = |g: &Obj| !f.taken && !e.is_touch() && !is_item(g) && crate::handlers::item_of(g).as_ref() == Some(o);
    let from_own = grabber.as_ref().is_some_and(own);
    f.taken = f.taken || grabber.is_some();
    if f.taken && !from_own || hidden || !usable(o) {
        return;
    }
    let button = if e.is_touch() { 1 } else { e.button };
    if o.num(i::FOCUS_POLICY) as u32 & focus::BY_CLICK != 0 && accepts(o, button) {
        focus::force(o, 0);
    }
    let Some(i) = input(o) else { return };
    if !offer(s, o, i, e) {
        return;
    }
    f.taken = true;
    // The press may have hidden the item, or given the grab to another.
    if usable(o) && (from_own || s.grabber(e.id).is_none()) {
        s.grab(e.id, o);
    } else if s.grabber(e.id).is_none_or(|g| g != *o) {
        i.canceled_point(o, e.id);
    }
}

/// Handlers make their item take every button.
fn accepts(o: &Obj, button: u32) -> bool {
    let s = station(o);
    s.buttons.get() & button != 0 || !s.handlers.borrow().is_empty()
}

fn offer(s: &Scene, o: &Obj, i: &dyn Input, e: &Pointer) -> bool {
    if e.is_touch() && station(o).touch.get() {
        return i.touch(o, e);
    }
    let mouse = !e.is_touch() || s.0.pointer.as_mouse.get().is_none_or(|id| id == e.id);
    let button = if e.is_touch() { 1 } else { e.button };
    let accepted = mouse && accepts(o, button) && i.press(o, e);
    if accepted && e.is_touch() {
        s.0.pointer.as_mouse.set(Some(e.id));
        if is_double_tap(s, e) && usable(o) {
            i.double_press(o, e);
        }
    }
    accepted
}

fn is_double_tap(s: &Scene, e: &Pointer) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= DOUBLE_CLICK_DISTANCE;
    let tapped = &s.0.pointer.tapped;
    let double =
        tapped.get().is_some_and(|(ms, at)| is_soon(s, ms, e) && near(at.x, e.scene.x) && near(at.y, e.scene.y));
    tapped.set((!double).then_some((e.time_ms, e.scene)));
    double
}

/// Lets the items around `o` see an event for it first. `true` when one keeps it.
fn filter(o: &Obj, e: &Pointer, filtered: &mut Vec<Obj>) -> bool {
    for p in above(o) {
        if station(&p).filters.get() && !filtered.contains(&p) && usable(&p) {
            filtered.push(p.clone());
            if input(&p).is_some_and(|i| i.filter(&p, o, e)) {
                return true;
            }
        }
    }
    false
}

/// A move or a release, for those who have the point: first the one that has it alone, then those that only follow.
fn follow(s: &Scene, e: &Pointer) -> bool {
    let passive: Vec<Obj> =
        s.point(e.id, |p| p.passive.clone()).unwrap_or_default().iter().filter_map(WeakObj::upgrade).collect();
    let before = s.grabber(e.id);
    let done = match &before {
        Some(o) if is_item(o) => follow_item(s, o, &passive, e),
        Some(h) => {
            let kept = follow_handler(s, h, e);
            if e.phase == Phase::Release {
                s.release_by(e.id, h);
            }
            kept
        }
        None => false,
    };
    if !done {
        follow_passive(s, &passive, before.as_ref(), e);
    }
    if e.phase == Phase::Move
        && let Some(h) = before.as_ref().filter(|h| !is_item(h))
    {
        follow_handler_again(s, h, e);
    }
    before.is_some() || !passive.is_empty()
}

/// The items around see it before the item does. `true` when one keeps it.
fn follow_item(s: &Scene, o: &Obj, passive: &[Obj], e: &Pointer) -> bool {
    if filter(o, e, &mut Vec::new()) {
        return true;
    }
    for h in passive.iter().filter(|h| crate::handlers::item_of(h).as_ref() == Some(o)) {
        tell_passive(s, h, e);
    }
    let Some(i) = input(o) else { return false };
    if s.grabber(e.id).as_ref() != Some(o) {
        if !e.is_touch() {
            i.passed_by(o, e);
        }
    } else if e.is_touch() && station(o).touch.get() {
        i.touch(o, e);
    } else if e.phase == Phase::Release {
        i.released(o, e);
    } else {
        i.moved(o, e);
    }
    false
}

/// The items around may take the point from it, unless its item keeps it.
fn follow_handler(s: &Scene, h: &Obj, e: &Pointer) -> bool {
    if let Some(handling) = handling(h) {
        handling.pointer(h, e);
    }
    offer_around(s, h, e)
}

fn offer_around(s: &Scene, h: &Obj, e: &Pointer) -> bool {
    let has = s.grabber(e.id).as_ref() == Some(h);
    crate::handlers::item_of(h).is_some_and(|o| has && filter(&o, e, &mut Vec::new()))
}

/// Moves are offered around once more in the end, and the handler's item sees those of the mouse.
fn follow_handler_again(s: &Scene, h: &Obj, e: &Pointer) {
    if !e.is_touch() || s.is_passive_grabber(e.id, h) {
        offer_around(s, h, e);
    }
    let Some(o) = crate::handlers::item_of(h).filter(|o| !e.is_touch() && !o.is_destroyed()) else { return };
    if let Some(i) = input(&o) {
        i.passed_by(&o, e);
    }
}

/// Through a handler that follows the mouse, the items around its own are offered the point once more, unless one of
/// them has it.
fn follow_passive(s: &Scene, passive: &[Obj], before: Option<&Obj>, e: &Pointer) {
    let mut kept: Vec<(Obj, bool)> = Vec::new();
    let offered = before.is_none_or(|o| !e.is_touch() && is_item(o));
    for h in passive.iter().filter(|h| Some(*h) != before) {
        let Some(o) = crate::handlers::item_of(h).filter(|o| Some(o) != before) else { continue };
        let known = kept.iter().find(|(x, _)| *x == o).map(|(_, k)| *k);
        let keep = known.unwrap_or_else(|| {
            let had_by_list = before.is_some_and(|list| crate::handlers::scrolls(list, h));
            let keep = offered && !had_by_list && filter(&o, e, &mut Vec::new());
            kept.push((o, keep));
            keep
        });
        if !keep {
            tell_passive(s, h, e);
        }
    }
}

fn tell_passive(s: &Scene, h: &Obj, e: &Pointer) {
    if s.is_passive_grabber(e.id, h)
        && s.grabber(e.id).as_ref() != Some(h)
        && let Some(handling) = handling(h)
    {
        handling.pointer(h, e);
    }
}

/// All buttons are up: everyone lets go.
fn end(s: &Scene, id: u64) {
    let Some((exclusive, passive)) =
        s.point(id, |p| (std::mem::take(&mut p.exclusive), std::mem::take(&mut p.passive)))
    else {
        return;
    };
    if let Some(o) = exclusive.upgrade() {
        s.tell_handler(&o, Grab::Ungrab, id);
    }
    passive.iter().filter_map(WeakObj::upgrade).for_each(|h| s.tell_handler(&h, Grab::UngrabPassive, id));
}

/// Fingers may move more often than the screen shows: nobody hears of more than the latest move of each in a frame.
fn touch_frame(s: &Scene) -> bool {
    let state = &s.0.pointer;
    if state.waiting.borrow().iter().any(|f| f.phase != TouchPhase::Update) {
        let changed = state.waiting.take();
        flush_moves(s);
        *state.waiting.borrow_mut() = changed;
        return touch(s);
    }
    let mut delayed = state.delayed.borrow_mut();
    for f in state.waiting.take() {
        match delayed.iter_mut().find(|d| d.id == f.id) {
            Some(d) => *d = f,
            None => delayed.push(f),
        }
    }
    s.client().request_frame();
    true
}

fn flush_moves(s: &Scene) {
    let state = &s.0.pointer;
    let moves = state.delayed.take();
    if moves.is_empty() {
        return;
    }
    let later = state.waiting.replace(moves);
    touch(s);
    *state.waiting.borrow_mut() = later;
}

/// A finger is up: what it hovered over isn't any more.
fn untouch(s: &Scene, e: &Pointer) {
    let gone: Vec<WeakObj> = {
        let mut touched = s.0.pointer.touched.borrow_mut();
        touched.extract_if(.., |(id, _)| *id == e.id).map(|(_, h)| h).collect()
    };
    gone.iter().filter_map(WeakObj::upgrade).for_each(|h| hover_one(&h, e, Hover::Leave));
}

/// A frame of the touch screen. Everyone who hears of a finger can see where the others are by then.
fn touch(s: &Scene) -> bool {
    let state = &s.0.pointer;
    let changed = state.waiting.take();
    let frame = s.next_frame();
    let mut steps = Vec::new();
    for f in &changed {
        if f.phase != TouchPhase::Begin && s.pressed(f.id).is_none() {
            continue;
        }
        let phase = match f.phase {
            TouchPhase::Begin => Phase::Press,
            TouchPhase::Update => Phase::Move,
            TouchPhase::End | TouchPhase::Cancel => Phase::Release,
        };
        if f.phase == TouchPhase::Cancel {
            steps.push((f.phase, s.step(f.id, |_| ())));
            continue;
        }
        let e = s.step(f.id, |p| {
            p.step(phase, f.pos, f.time_ms);
            let held = phase != Phase::Release;
            p.pressure = if held { f.pressure } else { 0.0 };
            (p.button, p.buttons) = (u32::from(phase != Phase::Move), u32::from(held));
            p.frame = frame;
        });
        steps.push((f.phase, e));
    }
    let mut used = false;
    for (phase, e) in &steps {
        used |= match phase {
            TouchPhase::Begin => continue,
            TouchPhase::Update | TouchPhase::End => follow(s, e),
            TouchPhase::Cancel => cancel(s, e.id),
        };
    }
    let new: Vec<Pointer> = steps.iter().filter(|(p, _)| *p == TouchPhase::Begin).map(|(_, e)| e.clone()).collect();
    used |= !new.is_empty() && press(s, &new, &[]);
    for (_, e) in steps.iter().filter(|(p, _)| matches!(p, TouchPhase::End | TouchPhase::Cancel)) {
        untouch(s, e);
        end(s, e.id);
        if state.as_mouse.get() == Some(e.id) {
            state.as_mouse.set(None);
        }
        state.points.borrow_mut().retain(|p| p.e.id != e.id);
    }
    used
}

fn cancel(s: &Scene, id: u64) -> bool {
    let held = s.point(id, |p| (std::mem::take(&mut p.exclusive), std::mem::take(&mut p.passive)));
    let (exclusive, passive) = held.unwrap_or_default();
    if let Some(o) = exclusive.upgrade() {
        s.canceled(&o, id);
    }
    passive.iter().filter_map(WeakObj::upgrade).for_each(|h| s.tell_handler(&h, Grab::CancelPassive, id));
    true
}

// Finding what is where

/// Whether a point is over an item, or within `margin` of its rectangle.
pub(crate) fn reaches(o: &Obj, scene: Point, margin: f64) -> bool {
    within(o, to_local(o, scene), margin)
}

/// The children from the topmost down that something may answer in, with the point for each.
fn below(o: &Obj, p: Point) -> impl Iterator<Item = (Obj, Point)> {
    (!is_shut(o)).then(|| reach::below(o, p, |_| false)).into_iter().flatten()
}

fn is_shut(o: &Obj) -> bool {
    station(o).shut.get()
}

/// As [`reaches`], for a point in the item's own coordinates.
fn within(o: &Obj, p: Point, margin: f64) -> bool {
    if margin > 0.0 { item::local_rect(o).inflate(margin).reaches(p) } else { item::contains(o, p) }
}

fn clipped(o: &Obj, p: Point) -> bool {
    o.flag(i::CLIP) && !item::touches(o, p)
}

/// The items under a point that take presses, the topmost first.
pub(crate) fn under(s: &Scene, p: Point) -> Vec<Obj> {
    fn find(o: &Obj, p: Point, out: &mut Vec<Obj>) {
        if !usable(o) || clipped(o, p) {
            return;
        }
        let mut own = Some(());
        let mut add = |out: &mut Vec<Obj>| {
            if own.take().is_some() && takes(o, p) {
                out.push(o.clone());
            }
        };
        for (c, p) in below(o, p) {
            if c.num(i::Z) < 0.0 {
                add(out);
            }
            find(&c, p, out);
        }
        add(out);
    }
    let (mut out, (top, at)) = (Vec::new(), top(s, p));
    find(top, at, &mut out);
    out
}

/// The items under several points with the points over each. Those of the first point go first where the order is open.
fn under_all(s: &Scene, points: &[Pointer]) -> Vec<(Obj, Vec<usize>)> {
    let mut out: Vec<(Obj, Vec<usize>)> = Vec::new();
    for (n, e) in points.iter().enumerate() {
        let mut from = out.len();
        for o in under(s, e.scene).into_iter().rev() {
            match out.iter().position(|(x, _)| *x == o) {
                Some(at) => {
                    out[at].1.push(n);
                    from = at;
                }
                None => out.insert(from, (o, vec![n])),
            }
        }
    }
    out
}

fn takes(o: &Obj, p: Point) -> bool {
    let s = station(o);
    let margin = s.handlers.borrow().iter().filter_map(|(h, f)| Some(f.margin(&h.upgrade()?))).fold(0.0, f64::max);
    let wants = !s.handlers.borrow().is_empty()
        || s.buttons.get() != 0
        || s.touch.get()
        || s.shut.get()
        || o.num(i::FOCUS_POLICY) as u32 & focus::BY_CLICK != 0;
    wants && (item::contains(o, p) || margin > 0.0 && item::local_rect(o).inflate(margin).reaches(p))
}

fn wheel(o: &Obj, p: Point, w: &Wheel) -> bool {
    if !usable(o) || clipped(o, p) {
        return false;
    }
    if is_shut(o) {
        return item::contains(o, p);
    }
    if below(o, p).any(|(c, p)| wheel(&c, p, w)) {
        return true;
    }
    // All of an item's handlers hear of it. `blocking` is about what is around and behind the item.
    let mut taken = false;
    for (h, handling) in handlers(o) {
        taken |= !h.is_destroyed() && within(o, p, handling.margin(&h)) && handling.wheel(&h, w);
    }
    if taken {
        return true;
    }
    if !usable(o) || !item::contains(o, p) {
        return false;
    }
    if o.num(i::FOCUS_POLICY) as u32 & focus::BY_WHEEL != 0 {
        focus::force(o, 0);
    }
    input(o).is_some_and(|i| i.wheel(o, w))
}

fn pinch(o: &Obj, p: Point, e: &Pinch) -> bool {
    if !usable(o) || clipped(o, p) {
        return false;
    }
    is_shut(o) && item::contains(o, p)
        || below(o, p).any(|(c, p)| pinch(&c, p, e))
        || handlers(o).iter().any(|(h, f)| within(o, p, f.margin(h)) && f.pinch(h, e))
        || item::contains(o, p) && input(o).is_some_and(|i| i.pinch(o, e))
}

// Hovering

/// Tells what is under the mouse. The topmost item that follows it and those around it count, not what is behind.
fn hover(s: &Scene, e: &Pointer) -> bool {
    let before = s.0.pointer.hovered.borrow().clone();
    let mut around: Vec<Obj> = Vec::new();
    for o in before.iter().filter_map(WeakObj::upgrade).filter_map(|o| owner(&o)) {
        let mut at = Some(o);
        while let Some(o) = at.filter(|o| !around.contains(o)) {
            at = parent_item(&o);
            around.push(o);
        }
    }
    let mut search = Search { before: &before, around, now: Vec::new(), told: Vec::new(), blocked: false };
    let (top, at) = top(s, e.scene);
    search.visit(top, at);
    let Search { now, told, .. } = search;
    now.iter().for_each(mark);
    // The list is right for anyone who hides something on the way.
    s.0.pointer.hovered.borrow_mut().splice(0..0, now.iter().map(Obj::downgrade));
    for (o, how) in told.iter().filter(|(o, _)| !o.is_destroyed()) {
        hover_one(o, e, *how);
    }
    leave(s, e, &now);
    !now.is_empty()
}

/// The mouse isn't over the hovered things any more, but for those in `stay`.
fn leave(s: &Scene, e: &Pointer, stay: &[Obj]) {
    let mut kept: Vec<WeakObj> = Vec::new();
    let mut gone: Vec<WeakObj> = Vec::new();
    for w in s.0.pointer.hovered.take() {
        let list = if stay.iter().any(|o| w.is(o)) { &mut kept } else { &mut gone };
        if !list.iter().any(|k| k.same(&w)) {
            list.push(w);
        }
    }
    *s.0.pointer.hovered.borrow_mut() = kept;
    gone.iter().filter_map(WeakObj::upgrade).for_each(|o| hover_one(&o, e, Hover::Leave));
}

fn hover_one(o: &Obj, e: &Pointer, how: Hover) {
    if let Some(h) = handling(o) {
        h.hover(o, e, how);
    } else if is_item(o)
        && let Some(i) = input(o)
    {
        i.hover(o, e, how);
    }
}

/// What the mouse is over, from the top down.
struct Search<'a> {
    before: &'a [WeakObj],
    /// The items of those and what they are in, which hear in the usual order that they were left.
    around: Vec<Obj>,
    now: Vec<Obj>,
    /// In the order they hear of it.
    told: Vec<(Obj, Hover)>,
    blocked: bool,
}

impl Search<'_> {
    fn visit(&mut self, o: &Obj, p: Point) -> bool {
        if !o.flag(i::VISIBLE) || clipped(o, p) {
            return false;
        }
        let found = self.visit_shown(o, p);
        self.blocked = self.blocked || station(o).shields.get() && o.flag(i::ENABLED);
        found || self.blocked
    }

    fn visit_shown(&mut self, o: &Obj, p: Point) -> bool {
        if is_shut(o) {
            let kept = self.before.iter().filter_map(WeakObj::upgrade);
            self.now.extend(kept.filter(|w| owner(w).is_some_and(|i| i == *o || above(&i).any(|a| a == *o))));
            return item::contains(o, p);
        }
        let mut found = false;
        for (c, p) in self.below(o, p) {
            if self.visit(&c, p) {
                found = true;
                break;
            }
        }
        if self.blocked {
            return true;
        }
        let inside = item::contains(o, p);
        if inside && station(o).hovers.get() && input(o).is_none_or(|i| i.hover_at(o, p)) {
            self.reach(o);
            found |= input(o).is_none_or(|i| i.heeds_hover(o, p));
        }
        for (h, handling) in handlers(o) {
            let margin = handling.margin(&h);
            let reached = inside || margin > 0.0 && item::local_rect(o).inflate(margin).reaches(p);
            if reached && let Some(blocks) = handling.hovers(&h) {
                self.reach(&h);
                found = true;
                self.blocked |= blocks;
            }
        }
        found
    }

    fn below(&self, o: &Obj, p: Point) -> SmallVec<[(Obj, Point); 4]> {
        reach::below(o, p, |c| self.around.iter().any(|o| c.is(o))).collect()
    }

    fn was_over(&self, o: &Obj) -> bool {
        self.before.iter().any(|w| w.is(o))
    }

    // Qt delivers hover even through a disabled parent. The item's own
    // hoverEnabled or the handler's enabled still decides who listens.
    fn reach(&mut self, o: &Obj) {
        let how = if self.was_over(o) { Hover::Move } else { Hover::Enter };
        self.told.push((o.clone(), how));
        self.now.push(o.clone());
    }
}

fn update_cursor(s: &Scene, p: Point) {
    let (top, at) = top(s, p);
    let shape = find_cursor(top, at).unwrap_or_default();
    if s.0.pointer.cursor.replace(shape) != shape {
        s.client().set_cursor(shape);
    }
}

fn find_cursor(o: &Obj, p: Point) -> Option<CursorShape> {
    if !usable(o) || clipped(o, p) {
        return None;
    }
    let child = reach::below(o, p, |_| false).find_map(|(c, p)| find_cursor(&c, p));
    child.or_else(|| {
        let of_handler = || handlers(o).iter().find_map(|(h, f)| f.cursor(h));
        if item::contains(o, p) { of_handler().or_else(|| station(o).cursor.get()) } else { None }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hovering_the_same_point_again_announces_it() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                id: win
                property string points
                HoverHandler { onPointChanged: if (hovered) win.points += point.position.x + ";" }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(100., 100.));
        s.advance(std::time::Instant::now());
        let pos = Point::new(50., 20.);
        for _ in 0..2 {
            s.input(&InputEvent::PointerMove { pos, modifiers: dux_scene::Modifiers(0), time_ms: 0 });
            s.input(&InputEvent::PointerLeave);
        }
        assert_eq!(w.get_named("points").unwrap().text().as_ref(), "50;50;");
    }

    #[test]
    fn disabled_parent_allows_hover_but_not_its_childs_cursor() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property bool over: front.containsMouse
                property bool behind: back.containsMouse
                property bool handled: handler.hovered
                MouseArea { id: back; anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor }
                Item {
                    enabled: false; opacity: 0; anchors.fill: parent
                    MouseArea { id: front; width: 50; height: 100; hoverEnabled: true; cursorShape: Qt.IBeamCursor }
                    Item { x: 50; width: 50; height: 100; HoverHandler { id: handler; cursorShape: Qt.IBeamCursor } }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(150.0, 100.0));
        s.advance(std::time::Instant::now());
        for (x, expected) in [(125., [false, true, false]), (25., [true, false, false]), (75., [false, false, true])] {
            let pos = Point::new(x, 20.0);
            s.input(&InputEvent::PointerMove { pos, modifiers: dux_scene::Modifiers(0), time_ms: 20 });
            assert_eq!(["over", "behind", "handled"].map(|k| w.get_named(k).unwrap().truthy()), expected);
            assert_eq!(s.0.pointer.cursor.get(), CursorShape(13));
        }
    }

    #[test]
    fn hiding_a_clicked_row_clears_hover_even_when_an_overlay_received_the_move() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property bool inside: back.containsMouse
                Item {
                    anchors.fill: parent
                    MouseArea {
                        id: back; anchors.fill: parent; hoverEnabled: true
                        onClicked: parent.visible = false
                    }
                    Item {
                        enabled: false; anchors.fill: parent
                        MouseArea { anchors.fill: parent; hoverEnabled: true }
                    }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(100., 100.));
        s.advance(std::time::Instant::now());
        let pos = Point::new(20., 20.);
        let button = dux_scene::Button::LEFT;
        let modifiers = dux_scene::Modifiers(0);
        s.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 10 });
        assert!(!w.get_named("inside").unwrap().truthy());
        s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 20 });
        assert!(w.get_named("inside").unwrap().truthy());
        s.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: 30 });
        assert!(!w.get_named("inside").unwrap().truthy());
    }

    /// Walks pass by items that nothing in them hears, until something does.
    #[test]
    fn what_begins_to_listen_deep_down_is_found() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                id: win
                property string log
                property int step
                onStepChanged: {
                    if (step === 1) { area.parent = deep; hover.parent = deep }
                    if (step === 2) { area.parent = null; hover.parent = aside }
                    if (step === 3) rows.model = 1
                }
                Item { width: 100; height: 100; Item { Item { id: deep; width: 100; height: 100; Text { text: "a" } } } }
                Item { Repeater { id: rows; model: 0; Rectangle { width: 100; height: 100
                    Item { WheelHandler { onWheel: log += "row;" } width: 100; height: 100 } } } }
                property Item apart: MouseArea { id: area; width: 100; height: 100; onWheel: log += "area;" }
                Item { id: aside; x: 150; width: 10; height: 10; HoverHandler { id: hover; onHoveredChanged: log += `hover ${hovered};` } }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        let slot = |n| w.ty().slot(dux_engine::Atom::new(n)).unwrap();
        let at = |step: i32| {
            w.set(slot("log"), dux_engine::Value::str(""));
            w.set(slot("step"), f64::from(step));
            s.advance(std::time::Instant::now());
            let (pos, modifiers, time_ms) = (Point::new(50.0, 50.0), dux_scene::Modifiers(0), 20);
            s.input(&InputEvent::PointerMove { pos, modifiers, time_ms });
            let (angle, phase) = (Point::new(0.0, 120.0), dux_scene::ScrollPhase::None);
            s.input(&InputEvent::Wheel { pos, angle, pixels: None, inverted: false, phase, modifiers, time_ms });
            w.string(slot("log")).to_string()
        };
        assert_eq!(at(0), "");
        assert_eq!(at(1), "hover true;area;");
        assert_eq!(at(2), "hover false;");
        assert_eq!(at(3), "row;");
    }

    /// The compositor takes the mouse with the button held, as for a move, and never tells of the release.
    #[test]
    fn a_press_that_is_taken_away_is_no_click() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property string log
                MouseArea {
                    width: 100; height: 100
                    onPressed: log += "pressed;"; onReleased: log += "released;"; onCanceled: log += "canceled;"; onClicked: log += "clicked;"
                }
                Item { y: 100; width: 100; height: 100
                    TapHandler { gesturePolicy: TapHandler.ReleaseWithinBounds; onPressedChanged: log += `tap ${pressed};`; onTapped: log += "tapped;" }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        let log = w.ty().slot(dux_engine::Atom::new("log")).unwrap();
        let at = |y: f64, taken: bool| {
            w.set(log, dux_engine::Value::str(""));
            let (pos, button, modifiers) = (Point::new(50.0, y), dux_scene::Button::LEFT, dux_scene::Modifiers(0));
            s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 0 });
            if taken {
                s.input(&InputEvent::PointerCancel);
                s.input(&InputEvent::PointerLeave);
            } else {
                s.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: 10 });
            }
            w.string(log).to_string()
        };
        assert_eq!(at(50.0, true), "pressed;canceled;");
        assert_eq!(at(50.0, false), "pressed;released;clicked;");
        assert_eq!(at(150.0, true), "tap true;tap false;");
        assert_eq!(at(150.0, false), "tap true;tapped;tap false;");
    }

    #[test]
    fn clipped_child_cannot_start_a_drag_on_the_bottom_edge() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property real offset: view.contentY
                Flickable { id: view; width: 100; height: 100; clip: true; contentHeight: 500
                    MouseArea { width: 100; height: 500 }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200., 200.));
        s.advance(std::time::Instant::now());
        let modifiers = dux_scene::Modifiers(0);
        let pos = Point::new(50., 100.);
        s.input(&InputEvent::PointerPress { pos, button: dux_scene::Button::LEFT, modifiers, time_ms: 20 });
        for time_ms in [40, 60, 80] {
            s.input(&InputEvent::PointerMove { pos: Point::new(50., 120. - time_ms as f64), modifiers, time_ms });
        }
        assert_eq!(w.get_named("offset").unwrap().number(), 0.);
    }

    #[test]
    fn passive_drag_enters_after_the_press() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property real offset: view.contentY
                Flickable { id: view; width: 300; height: 200; clip: true; contentHeight: 800
                    boundsBehavior: Flickable.StopAtBounds
                    DragHandler { target: null; yAxis.enabled: false }
                    TapHandler { onTapped: view.contentY = 48 }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(400., 400.));
        s.advance(std::time::Instant::now());
        let modifiers = dux_scene::Modifiers(0);
        let button = dux_scene::Button::LEFT;
        let pos = Point::new(40., 150.);
        s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 20 });
        s.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: 50 });
        assert_eq!(w.get_named("offset").unwrap().number(), 48.);
        let pos = Point::new(40., 200.);
        s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 650 });
        for i in 1..=12 {
            let pos = Point::new(40., 200. - (140. * i as f64 / 12.).round());
            s.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 710 + i * 12 });
        }
        // Qt 6.12.1 starts at the third sample, from the last press offset.
        assert_eq!(w.get_named("offset").unwrap().number(), 105.);
    }

    /// The host's own distance, as dux-qt-runtime gives Qt one, counts for everything that drags.
    #[test]
    fn what_drags_starts_at_the_hosts_distance() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property bool shown
                property string log
                Loader { active: shown; sourceComponent: Flickable { width: 100; height: 100; contentHeight: 500
                    onDraggingChanged: log += `dragging ${dragging};`
                    MouseArea { id: area }
                    Item { DragHandler { id: drag } TapHandler { id: tap } }
                    MouseArea { id: again; drag.threshold: 3 }
                    Component.onCompleted: {
                        again.drag.threshold = undefined
                        log += [area.drag.threshold, drag.dragThreshold, tap.dragThreshold, again.drag.threshold] + ";"
                    } } }
            }"#,
        );
        let slot = |n| w.ty().slot(dux_engine::Atom::new(n)).unwrap();
        dux_engine::qt_api::style_hints(w.engine()).set(dux_engine::qt_api::hints::DRAG_DISTANCE, 8);
        w.set(slot("shown"), true);
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        s.advance(std::time::Instant::now());
        let modifiers = dux_scene::Modifiers(0);
        let go = |y, time_ms| s.input(&InputEvent::PointerMove { pos: Point::new(50.0, y), modifiers, time_ms });
        go(90.0, 20);
        let (pos, button) = (Point::new(50.0, 90.0), dux_scene::Button::LEFT);
        s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 40 });
        go(82.0, 60);
        go(81.0, 80);
        assert_eq!(&*w.string(slot("log")), "8,8,8,8;");
        go(80.0, 100);
        assert_eq!(&*w.string(slot("log")), "8,8,8,8;dragging true;");
    }

    /// What was hovered or pressed in another place still loses that when the item it is in now is hidden.
    #[test]
    fn what_has_the_pointer_loses_it_wherever_it_went() {
        // Each time the smallest item that has it in it is hidden.
        for steps in [&[3][..], &[1, 4], &[1, 2, 5], &[1, 2, 6]] {
            let w = crate::fixture::create(
                r#"import QtQuick
                Window {
                    id: win
                    property string log
                    property int step
                    onStepChanged: {
                        if (step === 1) moving.parent = fresh
                        if (step === 2) top.parent = fresher
                        if (step === 3) moving.visible = false
                        if (step === 4) fresh.visible = false
                        if (step === 5) fresher.visible = false
                        if (step === 6) shown.visible = false
                    }
                    Item { id: shown; width: 100; height: 100
                        Item { id: fresher; width: 100; height: 100 }
                        Item { id: top; width: 100; height: 100
                            Item { id: fresh; width: 100; height: 100 }
                            Item { id: moving; width: 100; height: 100
                                HoverHandler { onHoveredChanged: log += `hover ${hovered};` }
                                MouseArea { width: 100; height: 100; onPressed: log += "pressed;"; onCanceled: log += "canceled;" }
                            }
                        }
                    }
                }"#,
            );
            let s = crate::window::scene_of(&w).unwrap();
            s.set_size(dux_scene::Size::new(200.0, 200.0));
            let slot = |n| w.ty().slot(dux_engine::Atom::new(n)).unwrap();
            let (pos, modifiers) = (Point::new(50.0, 50.0), dux_scene::Modifiers(0));
            s.input(&InputEvent::PointerMove { pos, modifiers, time_ms: 20 });
            let button = dux_scene::Button::LEFT;
            s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms: 40 });
            assert_eq!(&*w.string(slot("log")), "hover true;pressed;");
            w.set(slot("log"), dux_engine::Value::str(""));
            for step in steps {
                w.set(slot("step"), f64::from(*step));
            }
            let log = w.string(slot("log"));
            assert!(log.contains("canceled;") && log.contains("hover false;"), "{steps:?}: {log}");
        }
    }

    /// Backends send only the fingers that changed.
    #[test]
    fn resting_fingers_are_still_there() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property string log
                Item {
                    width: 200; height: 200
                    PinchHandler {
                        target: null
                        onActiveChanged: log += `active ${active};`
                        onScaleChanged: log += `scale ${activeScale.toFixed(2)};`
                    }
                }
                PinchArea {
                    x: 200; width: 200; height: 200
                    onPinchStarted: p => log += `started ${p.pointCount};`
                    onPinchUpdated: p => log += `updated ${p.scale};`
                    onPinchFinished: log += "finished;"
                }
                MultiPointTouchArea {
                    x: 400; width: 200; height: 200
                    onUpdated: p => log += `points ${p.map(p => p.x)};`
                    onTouchUpdated: p => log += `down ${p.length};`
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(600.0, 200.0));
        let clock = Cell::new(0);
        let frame = |fingers: &[(u64, TouchPhase, f64)]| {
            clock.set(clock.get() + 20);
            for &(id, phase, x) in fingers {
                let pos = Point::new(x, 50.0);
                s.input(&InputEvent::Touch { id, phase, pos, pressure: 1.0, time_ms: clock.get() });
            }
            s.input(&InputEvent::TouchFrame);
            s.look();
        };
        let slot = w.ty().slot(dux_engine::Atom::new("log")).unwrap();
        let play = |x: f64| {
            w.set(slot, dux_engine::Value::str(""));
            frame(&[(0, TouchPhase::Begin, x + 50.0), (1, TouchPhase::Begin, x + 100.0)]);
            frame(&[(1, TouchPhase::Update, x + 125.0), (0, TouchPhase::Update, x + 25.0)]);
            frame(&[(1, TouchPhase::Update, x + 175.0)]);
            frame(&[(0, TouchPhase::End, x + 25.0)]);
            frame(&[(1, TouchPhase::End, x + 175.0)]);
            w.string(slot).to_string()
        };
        assert_eq!(play(0.0), "active true;scale 1.50;active false;");
        assert_eq!(play(200.0), "started 2;updated 1.5;updated 1.5;finished;");
        assert_eq!(play(400.0), "down 2;points 25,125;down 2;points 25,175;down 2;points 175;down 1;down 0;");
    }

    #[test]
    fn a_finger_moves_in_order_without_a_frame_between() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property string log
                MultiPointTouchArea {
                    width: 200; height: 200
                    onUpdated: p => log += `${p[0].x};`
                    onReleased: p => log += `up ${p[0].x};`
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        let touch = |phase, x, time_ms| {
            s.input(&InputEvent::Touch { id: 0, phase, pos: Point::new(x, 50.0), pressure: 1.0, time_ms });
        };
        touch(TouchPhase::Begin, 5.0, 0);
        s.input(&InputEvent::TouchFrame);
        s.look();
        touch(TouchPhase::Update, 10.0, 10);
        s.input(&InputEvent::TouchFrame);
        touch(TouchPhase::Update, 30.0, 20);
        touch(TouchPhase::End, 30.0, 20);
        s.input(&InputEvent::TouchFrame);
        let log = w.ty().slot(dux_engine::Atom::new("log")).unwrap();
        assert_eq!(&*w.string(log), "30;up 30;");
    }
}
