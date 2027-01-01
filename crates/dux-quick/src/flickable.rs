//! `Flickable`: moves its content with the pointer, the wheel and the momentum of both. Item views build on it with [`Content`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_engine::{Ends, Engine, Error, Native, Obj, ObjList, SigId, Slot, Value, class, qt_api};
use dux_scene::{KeyEvent, Point, ScrollPhase};

use crate::animation::Change as Animated;
use crate::clock::{self, Subscription};
use crate::flick::{Bounds, Flick, Physics};
use crate::item::{self, Change, ITEM, is_item, item as i, parent_item};
use crate::pointer::{self, Phase, Pointer, Wheel};
use crate::scene::{self, Input};
use crate::view_transition::{self, Runner, TRANSITION, transition};

type R = Result<Value, Error>;

/// How long the pointer may rest before its release doesn't flick any more.
const REST_MS: u64 = 100;
const SAMPLES: usize = 3;
/// Each flick into the same direction while the last one still moves is faster by this much.
const BOOST: f64 = 0.25;

const DRAG_OVER_BOUNDS: u32 = 1;
const OVERSHOOT_BOUNDS: u32 = 2;
const AUTO_IF_NEEDED: u32 = 12;

const LEFT_OR_TOP: u32 = 1;
const RIGHT_OR_BOTTOM: u32 = 2;
const CENTER: u32 = 4;
const VISIBLE: u32 = 4096;
const CONTAIN: u32 = 8192;

class! {
    pub FLICKABLE "Flickable": ITEM, mod flickable {
        state: |_| Rc::new(State::default());
        default: "flickableData";
        tells: true;
        props {
            CONTENT_WIDTH "contentWidth": Ty::Real, flag::VIRTUAL => Def::Num(-1.0);
            CONTENT_HEIGHT "contentHeight": Ty::Real, flag::VIRTUAL => Def::Num(-1.0);
            CONTENT_X "contentX": Ty::Real;
            CONTENT_Y "contentY": Ty::Real;
            CONTENT_ITEM "contentItem": Ty::Object("Item"), flag::READONLY | flag::CONSTANT;
            TOP_MARGIN "topMargin": Ty::Real;
            BOTTOM_MARGIN "bottomMargin": Ty::Real;
            ORIGIN_Y "originY": Ty::Real, flag::READONLY;
            LEFT_MARGIN "leftMargin": Ty::Real;
            RIGHT_MARGIN "rightMargin": Ty::Real;
            ORIGIN_X "originX": Ty::Real, flag::READONLY;
            HORIZONTAL_VELOCITY "horizontalVelocity": Ty::Real, flag::READONLY;
            VERTICAL_VELOCITY "verticalVelocity": Ty::Real, flag::READONLY;
            BOUNDS_BEHAVIOR "boundsBehavior": Ty::Enum("BoundsBehavior") => Def::Num(3.0);
            BOUNDS_MOVEMENT "boundsMovement": Ty::Enum("BoundsMovement") => Def::Num(1.0);
            REBOUND "rebound": Ty::Object("Transition");
            MAXIMUM_FLICK_VELOCITY "maximumFlickVelocity": Ty::Real => Def::Num(2500.0);
            FLICK_DECELERATION "flickDeceleration": Ty::Real => Def::Num(1500.0);
            MOVING "moving": Ty::Bool, flag::READONLY;
            MOVING_HORIZONTALLY "movingHorizontally": Ty::Bool, flag::READONLY;
            MOVING_VERTICALLY "movingVertically": Ty::Bool, flag::READONLY;
            FLICKING "flicking": Ty::Bool, flag::READONLY;
            FLICKING_HORIZONTALLY "flickingHorizontally": Ty::Bool, flag::READONLY;
            FLICKING_VERTICALLY "flickingVertically": Ty::Bool, flag::READONLY;
            DRAGGING "dragging": Ty::Bool, flag::READONLY;
            DRAGGING_HORIZONTALLY "draggingHorizontally": Ty::Bool, flag::READONLY;
            DRAGGING_VERTICALLY "draggingVertically": Ty::Bool, flag::READONLY;
            FLICKABLE_DIRECTION "flickableDirection": Ty::Enum("FlickableDirection");
            INTERACTIVE "interactive": Ty::Bool => Def::Bool(true);
            PRESS_DELAY "pressDelay": Ty::Int;
            AT_X_END "atXEnd": Ty::Bool, flag::READONLY;
            AT_Y_END "atYEnd": Ty::Bool, flag::READONLY;
            AT_X_BEGINNING "atXBeginning": Ty::Bool, flag::READONLY => Def::Bool(true);
            AT_Y_BEGINNING "atYBeginning": Ty::Bool, flag::READONLY => Def::Bool(true);
            VISIBLE_AREA "visibleArea": Ty::Group(&VISIBLE_AREA), flag::READONLY | flag::CONSTANT;
            PIXEL_ALIGNED "pixelAligned": Ty::Bool;
            SYNCHRONOUS_DRAG "synchronousDrag": Ty::Bool;
            HORIZONTAL_OVERSHOOT "horizontalOvershoot": Ty::Real, flag::READONLY;
            VERTICAL_OVERSHOOT "verticalOvershoot": Ty::Real, flag::READONLY;
            ACCEPTED_BUTTONS "acceptedButtons": Ty::Enum("MouseButton"), flag::FINAL => Def::Num(1.0);
            FLICKABLE_DATA "flickableData": Ty::List(""), flag::COMPUTED;
            FLICKABLE_CHILDREN "flickableChildren": Ty::List("Item"), flag::COMPUTED;
        }
        signals {
            IS_AT_BOUNDARY_CHANGED "isAtBoundaryChanged";
            MOVEMENT_STARTED "movementStarted";
            MOVEMENT_ENDED "movementEnded";
            FLICK_STARTED "flickStarted";
            FLICK_ENDED "flickEnded";
            DRAG_STARTED "dragStarted";
            DRAG_ENDED "dragEnded";
        }
        methods {
            "resizeContent(double,double,QPointF)" => resize_content;
            "returnToBounds()" => |o, _| {
                go_back(o);
                Ok(Value::Undefined)
            };
            "flick(double,double)" => |o, a| {
                flick(o, [a[0].number(), a[1].number()]);
                Ok(Value::Undefined)
            };
            "cancelFlick()" => |o, _| {
                stop(o);
                Ok(Value::Undefined)
            };
            "positionViewAtChild(QQuickItem*,QQuickFlickable::PositionMode)(QQuickItem*,QQuickFlickable::PositionMode,QPointF)" => |o, a| {
                if let Some(to) = child_position(o, a) {
                    AXES.iter().zip([to.x, to.y]).for_each(|(x, n)| o.set(x.offset, n));
                }
                Ok(Value::Undefined)
            };
            "flickToChild(QQuickItem*,QQuickFlickable::PositionMode)(QQuickItem*,QQuickFlickable::PositionMode,QPointF)" => |o, a| {
                if let Some(to) = child_position(o, a) {
                    flick_to(o, to);
                }
                Ok(Value::Undefined)
            };
            "flickTo(QPointF)" => |o, a| {
                if let Some(Value::Point(p)) = a.first() {
                    flick_to(o, *p);
                }
                Ok(Value::Undefined)
            };
        }
        enums {
            "BoundsBehavior" { StopAtBounds = 0, DragOverBounds = 1, OvershootBounds = 2, DragAndOvershootBounds = 3 }
            "BoundsMovement" { FollowBoundsBehavior = 1 }
            "FlickableDirection" {
                AutoFlickDirection = 0, HorizontalFlick = 1, VerticalFlick = 2, HorizontalAndVerticalFlick = 3,
                AutoFlickIfNeeded = 12
            }
            "PositionMode" {
                AlignLeft = 1, AlignRight = 2, AlignHCenter = 4, AlignTop = 32, AlignBottom = 64, AlignVCenter = 128,
                AlignCenter = 132, Visible = 4096, Contain = 8192
            }
        }
    }
}

class! {
    VISIBLE_AREA "QQuickFlickableVisibleArea": dux_engine::builtin::QT_OBJECT, mod area {
        kind: Kind::Abstract("");
        state: |_| Rc::new(VisibleArea);
        props {
            X_POSITION "xPosition": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            Y_POSITION "yPosition": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            WIDTH_RATIO "widthRatio": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HEIGHT_RATIO "heightRatio": Ty::Real, flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
    }
}

struct VisibleArea;

impl Native for VisibleArea {
    /// Only changes from here on are told.
    fn adopted(&self, _: &Obj, owner: &Obj) {
        if owner.is_complete() {
            *state(owner).visible.borrow_mut() = [visible(owner, 0), visible(owner, 1)];
        }
    }

    fn read(&self, g: &Obj, slot: Slot) -> Value {
        let Some(o) = g.parent() else { return Value::Number(0.0) };
        let axis = usize::from(matches!(slot, area::Y_POSITION | area::HEIGHT_RATIO));
        let [position, ratio] = visible(&o, axis);
        Value::Number(if slot == AXES[axis].position { position } else { ratio })
    }
}

/// The properties that are there once for each direction.
struct Axis {
    offset: Slot,
    content: Slot,
    size: Slot,
    place: Slot,
    origin: Slot,
    before: Slot,
    after: Slot,
    velocity: Slot,
    at_beginning: Slot,
    at_end: Slot,
    overshoot: Slot,
    position: Slot,
    ratio: Slot,
}

const AXES: [Axis; 2] = [
    Axis {
        offset: flickable::CONTENT_X,
        content: flickable::CONTENT_WIDTH,
        size: i::WIDTH,
        place: i::X,
        origin: flickable::ORIGIN_X,
        before: flickable::LEFT_MARGIN,
        after: flickable::RIGHT_MARGIN,
        velocity: flickable::HORIZONTAL_VELOCITY,
        at_beginning: flickable::AT_X_BEGINNING,
        at_end: flickable::AT_X_END,
        overshoot: flickable::HORIZONTAL_OVERSHOOT,
        position: area::X_POSITION,
        ratio: area::WIDTH_RATIO,
    },
    Axis {
        offset: flickable::CONTENT_Y,
        content: flickable::CONTENT_HEIGHT,
        size: i::HEIGHT,
        place: i::Y,
        origin: flickable::ORIGIN_Y,
        before: flickable::TOP_MARGIN,
        after: flickable::BOTTOM_MARGIN,
        velocity: flickable::VERTICAL_VELOCITY,
        at_beginning: flickable::AT_Y_BEGINNING,
        at_end: flickable::AT_Y_END,
        overshoot: flickable::VERTICAL_OVERSHOOT,
        position: area::Y_POSITION,
        ratio: area::HEIGHT_RATIO,
    },
];

/// One of moving, flicking and dragging: for each direction, for either, and what tells of it.
struct Activity {
    axes: [Slot; 2],
    any: Slot,
    started: SigId,
    ended: SigId,
}

const MOVING: Activity = Activity {
    axes: [flickable::MOVING_HORIZONTALLY, flickable::MOVING_VERTICALLY],
    any: flickable::MOVING,
    started: flickable::MOVEMENT_STARTED,
    ended: flickable::MOVEMENT_ENDED,
};
const FLICKING: Activity = Activity {
    axes: [flickable::FLICKING_HORIZONTALLY, flickable::FLICKING_VERTICALLY],
    any: flickable::FLICKING,
    started: flickable::FLICK_STARTED,
    ended: flickable::FLICK_ENDED,
};
const DRAGGING: Activity = Activity {
    axes: [flickable::DRAGGING_HORIZONTALLY, flickable::DRAGGING_VERTICALLY],
    any: flickable::DRAGGING,
    started: flickable::DRAG_STARTED,
    ended: flickable::DRAG_ENDED,
};

impl Activity {
    fn now(&self, o: &Obj) -> [bool; 2] {
        self.axes.map(|s| o.flag(s))
    }

    fn set(&self, o: &Obj, on: [bool; 2]) {
        for (slot, on) in self.axes.into_iter().zip(on) {
            o.set(slot, on);
        }
        let any = on[0] || on[1];
        if o.flag(self.any) != any {
            o.set(self.any, any);
            o.emit(if any { self.started } else { self.ended }, &[]);
        }
    }

    fn add(&self, o: &Obj, on: [bool; 2]) {
        let was = self.now(o);
        self.set(o, [was[0] || on[0], was[1] || on[1]]);
    }
}

/// What an item view adds. Stateless: the state is the object's. `axis` is 0 for x and 1 for y.
#[allow(unused_variables)]
pub trait Content {
    /// How far the content goes, instead of from the origin to `contentWidth` or `contentHeight`.
    fn bounds(&self, view: &Obj, axis: usize) -> Option<Bounds> {
        None
    }
    /// What the visible area and the edges are parts of, where that isn't how far the content goes.
    fn reach(&self, view: &Obj, axis: usize) -> Option<Bounds> {
        self.bounds(view, axis)
    }
    /// Where a movement comes to rest that began at `from` and would end at `projected`.
    fn snap(&self, view: &Obj, axis: usize, from: f64, projected: f64) -> Option<f64> {
        None
    }
    /// Whether the view itself says where the content rests.
    fn places(&self, view: &Obj) -> bool {
        false
    }
    /// Whether `returnToBounds()` is there at once, where a Flickable takes its time.
    fn returns_at_once(&self, view: &Obj, axis: usize) -> bool {
        false
    }
    /// Whether the view itself goes to where the content begins.
    fn starts(&self, view: &Obj, axis: usize) -> bool {
        false
    }
    /// Goes back between the bounds in its own way. `false` glides there.
    fn returns(&self, view: &Obj) -> bool {
        false
    }
    /// The view moved or its size changed.
    fn moved(&self, view: &Obj) {}
    /// A release which did not stop a flick or turn into a drag.
    fn tapped(&self, view: &Obj, event: &Pointer) {}
    /// `true` takes the key.
    fn key(&self, view: &Obj, e: &KeyEvent) -> bool {
        false
    }
}

/// Gives a derived type its way with the content. For `Native::begin`.
pub fn set_content(o: &Obj, content: &'static dyn Content) {
    state(o).content.set(Some(content));
}

pub fn content_item(o: &Obj) -> Option<Obj> {
    o.obj(flickable::CONTENT_ITEM)
}

struct Press {
    id: u64,
    at: Point,
    /// The content's offset then.
    offset: [f64; 2],
    last_ms: u64,
    /// Where the pointer was last.
    last: Point,
    /// The press ended a movement. What is under it doesn't get it.
    stopped: bool,
    /// The flick it ended.
    flick: [f64; 2],
}

#[derive(Default)]
struct State {
    motion: RefCell<[Flick; 2]>,
    /// How far two fingers scrolled since they began, and when they last did.
    pushed: Cell<(Point, u64)>,
    by_touch_only: Cell<bool>,
    press: RefCell<Option<Press>>,
    /// A passive handler may bring a drag in without a press inside the viewport.
    last_origin: Cell<Option<[f64; 2]>>,
    /// The content's velocity in the last moves.
    samples: RefCell<Vec<Point>>,
    boost: Cell<f64>,
    /// Holds back a press for `pressDelay`.
    delay: Cell<Option<u64>>,
    frames: RefCell<Option<Subscription>>,
    began: Cell<Option<Instant>>,
    ms: Cell<u32>,
    /// The next change of an offset is a step of a movement.
    stepping: Cell<bool>,
    /// How far an offset was to go before the bounds held it.
    wanted: Cell<f64>,
    /// The offsets that were written before it was complete.
    given: Cell<[bool; 2]>,
    /// A press ended a flick. That is told once it is clear that no other follows.
    flick_ended: Cell<bool>,
    content: Cell<Option<&'static dyn Content>>,
    rebound: Rc<Runner>,
    rebounding: Cell<bool>,
    /// What was last told of the visible area.
    visible: RefCell<[[f64; 2]; 2]>,
    resources: RefCell<Vec<Obj>>,
}

fn state(o: &Obj) -> &State {
    o.state().expect("only flickables are moved")
}

// Geometry

fn content_size(o: &Obj, x: &Axis) -> f64 {
    let n = o.num(x.content);
    if n < 0.0 { o.num(x.size) } else { n }
}

/// Content without a size of its own fills the view between the margins.
fn size_content(o: &Obj, x: &Axis) {
    let n = o.num(x.content);
    if let Some(c) = content_item(o) {
        c.set(x.size, if n < 0.0 { o.num(x.size) - o.num(x.before) - o.num(x.after) } else { n });
    }
}

/// How far the content can be moved.
pub fn bounds(o: &Obj, axis: usize) -> Bounds {
    state(o).content.get().and_then(|c| c.bounds(o, axis)).unwrap_or_else(|| between_margins(o, axis))
}

/// What the visible area, the edges and a scroll bar are parts of: of a view also the margins beside its rows, which it
/// isn't moved over.
pub fn reach(o: &Obj, axis: usize) -> Bounds {
    state(o).content.get().and_then(|c| c.reach(o, axis)).unwrap_or_else(|| between_margins(o, axis))
}

fn between_margins(o: &Obj, axis: usize) -> Bounds {
    let x = &AXES[axis];
    let min = o.num(x.origin) - o.num(x.before);
    let max = o.num(x.origin) + content_size(o, x) + o.num(x.after) - o.num(x.size);
    Bounds { min, max: max.max(min) }
}

fn can_flick(o: &Obj, axis: usize) -> bool {
    let x = &AXES[axis];
    let (content, size) = (content_size(o, x), o.num(x.size));
    match o.num(flickable::FLICKABLE_DIRECTION) as u32 {
        0 => content != size,
        AUTO_IF_NEEDED => content > size,
        direction => direction & (1 << axis) != 0,
    }
}

fn physics(o: &Obj, axis: usize) -> Physics {
    let behavior = o.num(flickable::BOUNDS_BEHAVIOR) as u32;
    Physics {
        bounds: bounds(o, axis),
        viewport: o.num(AXES[axis].size),
        deceleration: o.num(flickable::FLICK_DECELERATION),
        maximum_velocity: o.num(flickable::MAXIMUM_FLICK_VELOCITY),
        drag_threshold: qt_api::drag_distance(o.engine()),
        drag_over_bounds: behavior & DRAG_OVER_BOUNDS != 0,
        overshoot_bounds: behavior & OVERSHOOT_BOUNDS != 0,
        synchronous_drag: o.flag(flickable::SYNCHRONOUS_DRAG),
    }
}

/// Puts the content where the offset says, and tells what that means.
fn place(o: &Obj, axis: usize, wanted: f64, tells_overshoot: bool) {
    let x = &AXES[axis];
    let now = o.num(x.offset);
    if let Some(c) = content_item(o) {
        c.set(x.place, -now);
    }
    let b = reach(o, axis);
    let (beginning, end) = (now <= b.min, now >= b.max);
    let edges = [(x.at_beginning, beginning), (x.at_end, end)];
    if edges.iter().any(|(slot, on)| o.flag(*slot) != *on) {
        o.emit(flickable::IS_AT_BOUNDARY_CHANGED, &[]);
        edges.iter().for_each(|(slot, on)| o.set(*slot, *on));
    }
    if tells_overshoot {
        o.set(x.overshoot, bounds(o, axis).overshoot(wanted));
    }
    if o.has_group(flickable::VISIBLE_AREA) {
        tell_visible(o, axis);
    }
    if let Some(c) = state(o).content.get() {
        c.moved(o);
    }
}

/// Where the visible part begins and how large it is, of the whole content.
fn visible(o: &Obj, axis: usize) -> [f64; 2] {
    let (x, b) = (&AXES[axis], reach(o, axis));
    let size = o.num(x.size);
    let whole = b.max - b.min + size;
    if whole > 0.0 { [(o.num(x.offset) - b.min) / whole, size / whole] } else { [0.0; 2] }
}

fn tell_visible(o: &Obj, axis: usize) {
    let now = visible(o, axis);
    let was = std::mem::replace(&mut state(o).visible.borrow_mut()[axis], now);
    let Some(g) = o.group(flickable::VISIBLE_AREA) else { return };
    for (n, slot) in [AXES[axis].position, AXES[axis].ratio].into_iter().enumerate() {
        if was[n] != now[n] {
            g.announce(slot);
        }
    }
}

/// A step of a movement.
fn move_to(o: &Obj, axis: usize, wanted: f64) {
    state(o).stepping.set(true);
    o.set(AXES[axis].offset, wanted);
    state(o).stepping.set(false);
    if !o.is_destroyed() {
        o.set(AXES[axis].overshoot, bounds(o, axis).overshoot(wanted));
    }
}

fn align(o: &Obj, n: f64) -> f64 {
    if o.flag(flickable::PIXEL_ALIGNED) { n.round() } else { n }
}

/// The size of something changed: content that rests outside its bounds goes back at once, and what rests inside
/// goes to a whole pixel.
fn extent_changed(o: &Obj, axis: usize) {
    let placed = state(o).content.get().is_some_and(|c| c.places(o));
    fit(o, axis, if placed { |now| now } else { f64::round });
}

/// Item views call it when their content or its bounds may have changed.
pub fn bounds_changed(o: &Obj, axis: usize, settles: bool) {
    if settles {
        fit(o, axis, |now| now);
    } else {
        place(o, axis, o.num(AXES[axis].offset), true);
    }
}

fn fit(o: &Obj, axis: usize, rest: fn(f64) -> f64) {
    let s = state(o);
    let idle = s.press.borrow().is_none() && !s.motion.borrow()[axis].moving() && !s.rebounding.get();
    let (now, b) = (o.num(AXES[axis].offset), bounds(o, axis));
    if idle && o.is_complete() {
        let to = if b.min < now && now < b.max { rest(now) } else { b.clamp(now) };
        if to != now {
            o.set(AXES[axis].offset, to);
        }
    }
    place(o, axis, o.num(AXES[axis].offset), true);
}

// Movement

/// Frames until nothing moves.
fn run(o: &Obj) {
    let s = state(o);
    let last = s.began.get().filter(|_| s.frames.borrow().is_some());
    let last = last.map(|began| began + Duration::from_millis(s.ms.get() as u64));
    s.began.set(Some(last.unwrap_or_else(|| clock::now(o.engine()))));
    s.ms.set(0);
    if s.frames.borrow().is_none() {
        let me = o.downgrade();
        let frames = clock::subscribe(o.engine(), move |now| {
            if let Some(o) = me.upgrade().filter(|o| !o.is_destroyed()) {
                advance(&o, now);
            }
        });
        *s.frames.borrow_mut() = Some(frames);
    }
}

fn advance(o: &Obj, now: Instant) {
    let s = state(o);
    let Some(began) = s.began.get() else { return };
    let ms = now.saturating_duration_since(began).as_millis() as u32;
    let passed = ms - s.ms.replace(ms).min(ms);
    for (axis, x) in AXES.iter().enumerate() {
        if !s.motion.borrow()[axis].moving() {
            continue;
        }
        let p = physics(o, axis);
        let mut m = s.motion.borrow()[axis];
        let (glided, turned) = (m.gliding(), m.turning());
        m.advance(p, passed);
        s.motion.borrow_mut()[axis] = m;
        move_to(o, axis, m.offset);
        o.set(x.velocity, m.velocity);
        if turned && !m.moving() {
            let snap = s.content.get().and_then(|c| c.snap(o, axis, m.offset, m.offset));
            if let Some(to) = snap {
                s.motion.borrow_mut()[axis].settle(to);
            }
        }
        if glided && !m.gliding() && m.moving() && rebound(o) {
            return;
        }
    }
    settle(o);
}

/// Ends what doesn't move any more.
fn settle(o: &Obj) {
    let s = state(o);
    let moving = s.motion.borrow().map(|m| m.moving());
    if s.rebounding.get() {
        return;
    }
    let rests = |a: &Activity| {
        let was = a.now(o);
        a.set(o, [was[0] && moving[0], was[1] && moving[1]]);
    };
    if moving == [false; 2] {
        s.frames.take();
    }
    rests(&FLICKING);
    if s.press.borrow().is_none() {
        if moving == [false; 2] && s.flick_ended.take() {
            o.emit(flickable::FLICK_ENDED, &[]);
        }
        rests(&MOVING);
    }
}

/// Content beyond its bounds returns with the `rebound` transition, when there is one.
fn rebound(o: &Obj) -> bool {
    let s = state(o);
    let Some(t) = o.obj(flickable::REBOUND).filter(|t| t.is_class(&TRANSITION) && t.flag(transition::ENABLED)) else {
        return false;
    };
    let Some(content) = content_item(o) else { return false };
    let mut changes: Vec<Animated> = (0..2)
        .filter(|axis| bounds(o, *axis).overshoot(o.num(AXES[*axis].offset)) != 0.0)
        .map(|axis| {
            let to = bounds(o, axis).clamp(o.num(AXES[axis].offset));
            Animated::new(&content, AXES[axis].place, Value::Number(-to))
        })
        .collect();
    if changes.is_empty() {
        return false;
    }
    let job = view_transition::build(&t, &mut changes, Some(&content), false);
    s.motion.borrow_mut().iter_mut().for_each(Flick::stop);
    s.frames.take();
    s.rebounding.set(true);
    let me = o.downgrade();
    s.rebound.start(&t, job, move || {
        let Some(o) = me.upgrade().filter(|o| !o.is_destroyed()) else { return };
        state(&o).rebounding.set(false);
        for (axis, x) in AXES.iter().enumerate() {
            move_to(&o, axis, bounds(&o, axis).clamp(o.num(x.offset)));
        }
        settle(&o);
    });
    true
}

fn go_back(o: &Obj) {
    match state(o).content.get().filter(|c| (0..2).any(|axis| c.returns_at_once(o, axis))) {
        Some(content) => {
            stop(o);
            content.returns(o);
        }
        None => _ = come_back(o),
    }
}

fn return_to_bounds(o: &Obj) {
    let s = state(o);
    if s.rebounding.get() || s.content.get().is_some_and(|c| c.returns(o)) || rebound(o) {
        return;
    }
    for axis in 0..2 {
        let p = physics(o, axis);
        s.motion.borrow_mut()[axis].return_to_bounds(p);
    }
    if s.motion.borrow().iter().any(Flick::moving) {
        run(o);
    }
}

/// `velocity` as the pointer's: down moves the content down.
pub fn flick(o: &Obj, velocity: [f64; 2]) {
    let s = state(o);
    let mut on = [false; 2];
    for axis in (0..2).filter(|a| velocity[*a] != 0.0 && can_flick(o, *a)) {
        let p = physics(o, axis);
        let mut m = s.motion.borrow()[axis];
        m.offset = o.num(AXES[axis].offset);
        m.flick(p, velocity[axis]);
        s.motion.borrow_mut()[axis] = m;
        on[axis] = m.gliding();
    }
    start(o, on);
}

pub fn flick_to(o: &Obj, to: Point) {
    let s = state(o);
    let mut on = [false; 2];
    for (axis, to) in [to.x, to.y].into_iter().enumerate() {
        let p = physics(o, axis);
        let mut m = s.motion.borrow()[axis];
        m.offset = o.num(AXES[axis].offset);
        m.flick_to(p, to);
        s.motion.borrow_mut()[axis] = m;
        on[axis] = m.gliding();
    }
    start(o, on);
}

fn start(o: &Obj, on: [bool; 2]) {
    if on == [false; 2] {
        return;
    }
    run(o);
    MOVING.add(o, on);
    FLICKING.add(o, on);
}

/// For content that something else scrolls.
pub fn set_moving(o: &Obj, on: [bool; 2]) {
    MOVING.set(o, on);
}

/// The content stays where it is.
pub fn stop(o: &Obj) {
    let s = state(o);
    s.rebound.stop();
    s.rebounding.set(false);
    s.motion.borrow_mut().iter_mut().for_each(Flick::stop);
    AXES.iter().for_each(|x| o.set(x.velocity, 0.0));
    settle(o);
}

fn resize_content(o: &Obj, a: &[Value]) -> R {
    let center = if let Some(Value::Point(p)) = a.get(2) { [p.x, p.y] } else { [0.0; 2] };
    for (axis, x) in AXES.iter().enumerate() {
        let (old, new) = (content_size(o, x), a[axis].number());
        if old != 0.0 {
            o.set(x.offset, o.num(x.offset) + center[axis] * new / old - center[axis]);
        }
        o.set(x.content, new);
    }
    return_to_bounds(o);
    Ok(Value::Undefined)
}

fn child_position(o: &Obj, a: &[Value]) -> Option<Point> {
    let (Some(Value::Object(child)), content) = (a.first(), content_item(o)?) else { return None };
    if !is_item(child) || !scene::is_within(child, &content) {
        return None;
    }
    let r = item::map(child, Some(&content))?.map_rect(item::local_rect(child));
    let mode = a[1].number() as u32;
    let off = if let Some(Value::Point(p)) = a.get(2) { *p } else { Point::default() };
    let along = |axis: usize, start: f64, size: f64, off: f64| {
        let (now, view) = (o.num(AXES[axis].offset), o.num(AXES[axis].size));
        if !can_flick(o, axis) {
            return if mode == VISIBLE { now } else { now + off };
        }
        let end = start + size;
        let beyond = start > now + view;
        let to = match (mode, mode >> (5 * axis) & 7) {
            (VISIBLE, _) if beyond => end - view,
            (VISIBLE, _) if end < now => start,
            (VISIBLE, _) => return now,
            (CONTAIN, _) => {
                let to = if end > now + view { end - view } else { now };
                // Qt compares with the old offset for y only: conformance quick/flick_align.
                if start < if axis == 0 { to } else { now } { start } else { to }
            }
            (_, LEFT_OR_TOP) => start,
            (_, RIGHT_OR_BOTTOM) => end - view,
            (_, CENTER) => start + (size - view) / 2.0,
            _ => return now,
        };
        bounds(o, axis).clamp(to) + off
    };
    Some(Point::new(along(0, r.x, r.w, off.x), along(1, r.y, r.h, off.y)))
}

// The pointer

struct Moves;

/// Another flickable between a pressed child and this one that can go where the pointer does.
fn inner_moves(o: &Obj, child: &Obj, axis: usize, by: f64) -> bool {
    let between = std::iter::successors(Some(child.clone()), parent_item).take_while(|x| x != o);
    between.filter(|x| x.is_class(&FLICKABLE)).any(|x| {
        let (now, b) = (x.num(AXES[axis].offset), bounds(&x, axis));
        x.flag(flickable::INTERACTIVE) && can_flick(&x, axis) && if by > 0.0 { now > b.min } else { now < b.max }
    })
}

fn wants(o: &Obj, e: &Pointer) -> bool {
    let button = if e.is_touch() { 1 } else { e.button };
    let allowed = e.is_touch() || !state(o).by_touch_only.get();
    allowed && o.flag(flickable::INTERACTIVE) && o.num(flickable::ACCEPTED_BUTTONS) as u32 & button != 0
}

/// A scroll view's content: the mouse has bars and a wheel for it.
pub fn drag_by_touch_only(o: &Obj) {
    if o.is_class(&FLICKABLE) {
        state(o).by_touch_only.set(true);
    }
}

fn pressed(o: &Obj, e: &Pointer, previous: Option<[f64; 2]>) {
    let s = state(o);
    let at = e.at(o);
    let stopped = o.flag(flickable::MOVING) || s.rebounding.get();
    let flick = if o.flag(flickable::FLICKING) { AXES.each_ref().map(|x| o.num(x.velocity)) } else { [0.0; 2] };
    let offset = previous.unwrap_or_else(|| AXES.each_ref().map(|x| o.num(x.offset)));
    s.last_origin.set(Some(offset));
    *s.press.borrow_mut() = Some(Press { id: e.id, at, offset, last_ms: e.time_ms, last: at, stopped, flick });
    s.samples.borrow_mut().clear();
    s.rebound.stop();
    s.rebounding.set(false);
    if o.flag(flickable::FLICKING) {
        s.flick_ended.set(true);
        FLICKING.axes.iter().for_each(|slot| o.set(*slot, false));
        o.set(flickable::FLICKING, false);
    }
    for (axis, at) in [at.x, at.y].into_iter().enumerate() {
        let m = &mut s.motion.borrow_mut()[axis];
        m.offset = offset[axis];
        m.press(at);
    }
    settle(o);
}

/// `true` while it drags. `child` has the pointer until then.
fn moved(o: &Obj, e: &Pointer, child: Option<&Obj>) -> bool {
    let s = state(o);
    let at = e.at(o);
    let (dt, from, again) = {
        let mut press = s.press.borrow_mut();
        let Some(p) = press.as_mut().filter(|p| p.id == e.id) else { return false };
        let again = std::mem::replace(&mut p.last, at) == at;
        (e.time_ms.saturating_sub(std::mem::replace(&mut p.last_ms, e.time_ms)) as u32, p.at, again)
    };
    // Offered the same move once more, it takes the point though there is nothing to drag by yet.
    if again && child.is_some() && s.motion.borrow().iter().any(Flick::crossed) {
        scene::set_keeps_grab(o, true);
        scene::of(o).iter().for_each(|s| s.grab(e.id, o));
        return true;
    }
    {
        let mut samples = s.samples.borrow_mut();
        if samples.len() == SAMPLES {
            samples.remove(0);
        }
        let limit = o.num(flickable::MAXIMUM_FLICK_VELOCITY).abs().min(f64::INFINITY);
        let capped = |v: f64| (-v).clamp(-limit, limit);
        samples.push(Point::new(capped(e.velocity.x), capped(e.velocity.y)));
    }
    let was = s.motion.borrow().map(|m| m.dragging());
    for (axis, (at, from)) in [(at.x, from.x), (at.y, from.y)].into_iter().enumerate() {
        let yields = || child.is_some_and(|c| inner_moves(o, c, axis, at - from));
        if can_flick(o, axis) && (was[axis] || !yields()) {
            let p = physics(o, axis);
            s.motion.borrow_mut()[axis].drag(p, at, dt);
        }
    }
    let motion = *s.motion.borrow();
    let on = motion.map(|m| m.dragging());
    if on == [false; 2] {
        // It drags from the next move on. Until then handlers outside of it can't take the point.
        if motion.iter().any(Flick::crossed) {
            scene::set_keeps_grab(o, true);
        }
        return false;
    }
    if on != was {
        cancel_delay(o);
        scene::set_keeps_grab(o, true);
        DRAGGING.set(o, on);
        MOVING.add(o, on);
        scene::of(o).iter().for_each(|s| s.grab(e.id, o));
    }
    for axis in (0..2).filter(|a| on[*a]) {
        move_to(o, axis, motion[axis].offset);
    }
    true
}

fn released(o: &Obj, e: &Pointer) {
    let s = state(o);
    let Some(p) = s.press.borrow().as_ref().map(|p| (p.last_ms, p.at, p.offset, p.flick)) else { return };
    let (last_ms, from, offset, flick) = p;
    let tap = !o.flag(flickable::DRAGGING) && s.press.borrow().as_ref().is_some_and(|p| !p.stopped);
    let samples = s.samples.take();
    let n = samples.len().max(1) as f64;
    let rested = e.time_ms.saturating_sub(last_ms) >= REST_MS;
    let mean = |f: fn(&Point) -> f64| if rested { 0.0 } else { samples.iter().map(f).sum::<f64>() / n };
    let velocity = [mean(|p| p.x), mean(|p| p.y)];
    let at = e.at(o);
    let travel = [at.x - from.x, at.y - from.y];
    let again = (0..2).any(|a| flick[a] * velocity[a] > 0.0);
    let boost = if again { s.boost.get().max(1.0) + BOOST } else { 1.0 };
    DRAGGING.set(o, [false; 2]);
    s.press.take();
    scene::set_keeps_grab(o, false);
    let mut flicks = [false; 2];
    for axis in 0..2 {
        let p = physics(o, axis);
        let limit = p.maximum_velocity.abs().min(f64::INFINITY);
        let speed = velocity[axis].clamp(-limit, limit) * boost;
        let p = Physics { maximum_velocity: p.maximum_velocity * boost, ..p };
        let snap = |projected| s.content.get().and_then(|c| c.snap(o, axis, offset[axis], projected));
        let mut m = s.motion.borrow()[axis];
        m.release(p, speed, travel[axis], snap);
        if !m.moving() && p.bounds.overshoot(m.offset) == 0.0 && travel == [0.0; 2] {
            m.offset = m.offset.round();
        }
        s.motion.borrow_mut()[axis] = m;
        flicks[axis] = m.gliding();
        if flicks[axis] {
            o.set(AXES[axis].velocity, m.velocity);
        } else if !m.moving() {
            o.set(AXES[axis].velocity, 0.0);
            move_to(o, axis, m.offset);
        }
    }
    s.boost.set(if flicks == [false; 2] { 1.0 } else { boost });
    if flicks == [false; 2] && rebound(o) {
        return;
    }
    if s.motion.borrow().iter().any(Flick::moving) {
        run(o);
    }
    if flicks != [false; 2] {
        s.flick_ended.set(false);
        FLICKING.add(o, flicks);
    }
    settle(o);
    if tap
        && let Some(content) = s.content.get()
        && !o.is_destroyed()
    {
        content.tapped(o, e)
    }
}

fn follows_another(o: &Obj, id: u64) -> bool {
    state(o).press.borrow().as_ref().is_some_and(|p| p.id != id)
}

/// The press went to someone else.
fn abandon(o: &Obj) {
    let s = state(o);
    cancel_delay(o);
    if s.press.take().is_none() {
        return;
    }
    s.samples.borrow_mut().clear();
    scene::set_keeps_grab(o, false);
    DRAGGING.set(o, [false; 2]);
    s.motion.borrow_mut().iter_mut().for_each(Flick::stop);
    return_to_bounds(o);
    settle(o);
}

fn cancel_delay(o: &Obj) -> bool {
    let Some(id) = state(o).delay.take() else { return false };
    o.engine().cancel(id);
    true
}

fn replay(o: &Obj, id: u64) {
    if let Some(s) = scene::of(o) {
        s.replay_press(id, o);
    }
}

impl Input for Moves {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        if !wants(o, e) {
            return false;
        }
        // `filter` may have seen it for a child that didn't want it.
        if state(o).press.borrow().is_none() {
            pressed(o, e, None);
        }
        true
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        moved(o, e, None);
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        if follows_another(o, e.id) {
            return;
        }
        if !cancel_delay(o) {
            return released(o, e);
        }
        replay(o, e.id);
        released(o, e);
        if let Some(s) = scene::of(o) {
            s.pass_on(e);
        }
    }

    fn canceled(&self, o: &Obj) {
        abandon(o);
    }

    fn canceled_point(&self, o: &Obj, id: u64) {
        if !follows_another(o, id) {
            abandon(o);
        }
    }

    fn filter(&self, o: &Obj, child: &Obj, e: &Pointer) -> bool {
        if follows_another(o, e.id) {
            // What is in it hears nothing of a finger that comes while another drags or may still do so.
            let is_held = o.flag(flickable::DRAGGING) || state(o).delay.get().is_some();
            return e.phase == Phase::Press && is_held;
        }
        if e.phase == Phase::Press {
            if !wants(o, e) || !pointer::reaches(o, e.scene, 0.0) || state(o).press.borrow().is_some() {
                return false;
            }
            pressed(o, e, None);
            let stopped = state(o).press.borrow().as_ref().is_some_and(|p| p.stopped);
            let delay = o.num(flickable::PRESS_DELAY).max(0.0) as u64;
            if !stopped && delay == 0 {
                return false;
            }
            let Some(s) = scene::of(o) else { return false };
            s.grab(e.id, o);
            if !stopped {
                let (me, id) = (o.downgrade(), e.id);
                let timer = o.engine().after(Duration::from_millis(delay), move || {
                    if let Some(o) = me.upgrade().filter(|o| !o.is_destroyed()) {
                        state(&o).delay.set(None);
                        replay(&o, id);
                    }
                });
                state(o).delay.set(Some(timer));
            }
            return true;
        }
        if scene::keeps_grab(child) {
            abandon(o);
            return false;
        }
        if e.phase == Phase::Move {
            let drags = state(o).motion.borrow().iter().any(|m| m.dragging() || m.crossed());
            if !drags && !pointer::reaches(o, e.scene, 0.0) {
                return false;
            }
            let s = state(o);
            // At a clipped edge the child can follow the mouse without grabbing
            // it. Qt starts counting moves on entry, from the last press offset.
            if !e.is_touch()
                && s.press.borrow().is_none()
                && !pointer::reaches(o, e.press, 0.0)
                && let Some(origin) = s.last_origin.get()
                && e.buttons & o.num(flickable::ACCEPTED_BUTTONS) as u32 != 0
                && o.flag(flickable::INTERACTIVE)
                && !s.by_touch_only.get()
                && scene::of(o).is_some_and(|scene| scene.grabber(e.id).is_none())
            {
                pressed(o, e, Some(origin));
                return false;
            }
            return moved(o, e, Some(child));
        }
        released(o, e);
        false
    }

    fn child_canceled(&self, o: &Obj, _: &Obj) {
        let id = state(o).press.borrow().as_ref().map(|p| p.id);
        let grabber = id.and_then(|id| scene::of(o)?.grabber(id));
        if grabber.as_ref() == Some(o) {
            return;
        }
        if !grabber.is_some_and(|g| pointer::owner(&g).is_some_and(|g| scene::is_within(&g, o))) {
            return abandon(o);
        }
        state(o).motion.borrow_mut().iter_mut().for_each(Flick::hold_back);
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        state(o).content.get().is_some_and(|c| c.key(o, e))
    }

    fn wheel(&self, o: &Obj, w: &Wheel) -> bool {
        if !o.flag(flickable::INTERACTIVE) {
            return false;
        }
        match w.phase {
            ScrollPhase::None => turned(o, w),
            ScrollPhase::Begin => {
                state(o).motion.borrow_mut().iter_mut().for_each(Flick::begin_pixels);
                // On macOS the first event moves already. It counts as one of those that only start a scroll.
                let moves = w.pixels.is_some_and(|p| p != Point::default());
                state(o).pushed.set((Point::default(), w.time_ms.saturating_sub(moves.into())));
                settle(o);
                moves && scrolled(o, w)
            }
            ScrollPhase::End => {
                // Momentum may follow, and goes on from here.
                state(o).motion.borrow_mut().iter_mut().for_each(Flick::stop);
                DRAGGING.set(o, [false; 2]);
                if come_back(o) {
                    return false;
                }
                settle(o);
                (0..2).filter(|a| can_flick(o, *a)).for_each(|a| fit(o, a, f64::round));
                false
            }
            ScrollPhase::Update | ScrollPhase::Momentum => scrolled(o, w),
        }
    }
}

fn turned(o: &Obj, w: &Wheel) -> bool {
    let angle = [w.angle.x, w.angle.y];
    let s = state(o);
    let mut on = [false; 2];
    let mut beyond = false;
    for axis in (0..2).filter(|a| angle[*a] != 0.0 && can_flick(o, *a)) {
        let p = physics(o, axis);
        beyond |= p.bounds.overshoot(Physics::turned(o.num(AXES[axis].offset), angle[axis])) != 0.0;
        let mut m = s.motion.borrow()[axis];
        m.offset = o.num(AXES[axis].offset);
        on[axis] = m.wheel(p, angle[axis]);
        s.motion.borrow_mut()[axis] = m;
    }
    if on == [false; 2] {
        return false;
    }
    run(o);
    MOVING.add(o, on);
    w.scrolled.set(true);
    // What is left of the turn goes on to whatever is around it.
    !beyond || o.num(flickable::BOUNDS_BEHAVIOR) != 0.0
}

/// Two fingers on a trackpad, or their momentum.
fn scrolled(o: &Obj, w: &Wheel) -> bool {
    let s = state(o);
    let by = w.pixels.unwrap_or_default();
    let (was, last) = s.pushed.get();
    let total = Point::new(was.x + by.x, was.y + by.y);
    s.pushed.set((total, w.time_ms));
    // Qt can't tell the speed of these, and leaves them out.
    if w.time_ms <= last {
        return true;
    }
    let ways = [can_flick(o, 0), can_flick(o, 1)];
    let follows = ways == [true; 2]
        || o.flag(flickable::MOVING)
        || if ways[0] { total.x.abs() >= total.y.abs() } else { total.y.abs() >= total.x.abs() };
    let mut on = [false; 2];
    let mut used = false;
    for (axis, by, total) in [(0, by.x, total.x), (1, by.y, total.y)].into_iter().filter(|a| follows && ways[a.0]) {
        let p = physics(o, axis);
        let mut m = s.motion.borrow()[axis];
        m.offset = o.num(AXES[axis].offset);
        if p.bounds.clamp(m.offset - by) != m.offset {
            w.scrolled.set(true);
        }
        let speed = by * 1000.0 / (w.time_ms - last) as f64;
        on[axis] = m.pixels(p, total, (w.phase != ScrollPhase::Momentum).then_some(speed));
        used |= m.offset > p.bounds.min && m.offset < p.bounds.max;
        s.motion.borrow_mut()[axis] = m;
    }
    if on != [false; 2] {
        let momentum = w.phase == ScrollPhase::Momentum;
        if momentum {
            DRAGGING.set(o, [false; 2]);
        } else {
            DRAGGING.add(o, on);
        }
        MOVING.add(o, on);
        if momentum {
            FLICKING.add(o, on);
        }
    }
    let motion = *s.motion.borrow();
    if motion.iter().any(Flick::moving) {
        run(o);
    }
    for axis in (0..2).filter(|a| on[*a]) {
        move_to(o, axis, motion[axis].offset);
    }
    used
}

/// Content that two fingers pushed beyond an end returns once they let go.
fn come_back(o: &Obj) -> bool {
    let beyond = (0..2).any(|axis| bounds(o, axis).overshoot(o.num(AXES[axis].offset)) != 0.0);
    if beyond {
        return_to_bounds(o);
    }
    beyond
}

fn add_child(o: &Obj, given: &Obj) {
    if let Some(c) = content_item(o) {
        item::add_child(&c, given);
    }
}

fn take_child(o: &Obj, given: &Obj) {
    if let Some(c) = content_item(o) {
        item::take_child(&c, given);
    }
}

fn add_data(o: &Obj, given: &Obj) {
    let s = state(o);
    if item::is_laid_out(given) {
        add_child(o, given);
    } else if !s.resources.borrow().contains(given) {
        s.append(o, flickable::FLICKABLE_DATA, given);
    }
}

fn take_data(o: &Obj, given: &Obj) {
    state(o).resources.borrow_mut().retain(|r| r != given);
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        let content = Obj::of(o.engine(), &ITEM);
        o.set_quiet(flickable::CONTENT_ITEM, Value::Object(content.clone()));
        content.set_parent(Some(o));
        item::set_parent_item(&content, Some(o));
        scene::set_input(o, &Moves);
        scene::set_buttons(o, 1);
        scene::set_filters(o, true);
        let me = o.downgrade();
        item::watch(&content, move |c, change| {
            if !matches!(change, Change::Geometry(_)) {
                return;
            }
            let Some(o) = me.upgrade().filter(|o| state(o).rebounding.get()) else { return };
            for (axis, x) in AXES.iter().enumerate() {
                move_to(&o, axis, -c.num(x.place));
            }
        });
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let Some(axis) = AXES.iter().position(|x| x.offset == slot) else { return Some(value) };
        // Writing the offset it has ends a movement too.
        if !self.stepping.get() && self.motion.borrow()[axis].moving() {
            self.motion.borrow_mut()[axis].stop();
            settle(o);
        }
        if !o.is_complete() {
            let mut given = self.given.get();
            given[axis] = true;
            self.given.set(given);
        }
        let wanted = value.number();
        if wanted.is_nan() || (wanted.is_infinite() && o.num(slot).is_infinite()) {
            return None;
        }
        let holds = o.num(flickable::BOUNDS_MOVEMENT) == 0.0;
        let to = align(o, if holds { bounds(o, axis).clamp(wanted) } else { wanted });
        self.wanted.set(wanted);
        if holds && to == o.num(slot) {
            o.set(AXES[axis].overshoot, bounds(o, axis).overshoot(wanted));
        }
        Some(Value::Number(to))
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if let Some(axis) = AXES.iter().position(|x| x.offset == slot) {
            let stepping = self.stepping.take();
            if !stepping && !self.rebounding.get() {
                self.motion.borrow_mut()[axis].offset = o.num(slot);
            }
            // A step tells of it last.
            place(o, axis, self.wanted.get(), !stepping);
            return;
        }
        for (axis, x) in AXES.iter().enumerate() {
            if slot == x.content || slot == x.size {
                size_content(o, x);
                if slot == x.content {
                    extent_changed(o, axis);
                }
            } else if [x.before, x.after, x.origin].contains(&slot) {
                size_content(o, x);
                extent_changed(o, axis);
            }
        }
        match slot {
            flickable::INTERACTIVE | flickable::ACCEPTED_BUTTONS => {
                let on = o.flag(flickable::INTERACTIVE);
                scene::set_buttons(o, if on { o.num(flickable::ACCEPTED_BUTTONS) as u32 } else { 0 });
                if !on {
                    abandon(o);
                    stop(o);
                }
            }
            _ => {}
        }
    }

    // Whoever hears of a new size can move the content, and only then it has to fit.
    fn announced(&self, o: &Obj, slot: Slot) {
        if let Some(axis) = AXES.iter().position(|x| x.size == slot) {
            extent_changed(o, axis);
        }
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        // Qt has only what isn't an item among the data.
        let all = match slot {
            flickable::FLICKABLE_DATA => self.resources.borrow().clone(),
            flickable::FLICKABLE_CHILDREN => content_item(o).iter().flat_map(item::children).collect(),
            _ => return Value::Undefined,
        };
        Value::List(ObjList::copied(o, slot, all))
    }

    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        match slot {
            flickable::FLICKABLE_DATA => Some(&Ends::Open { add: add_data, take: take_data }),
            flickable::FLICKABLE_CHILDREN => Some(&Ends::Open { add: add_child, take: take_child }),
            _ => None,
        }
    }

    fn append(&self, o: &Obj, slot: Slot, given: &Obj) -> bool {
        if !matches!(slot, flickable::FLICKABLE_DATA | flickable::FLICKABLE_CHILDREN) {
            return false;
        }
        if item::is_laid_out(given) {
            item::set_parent_item(given, content_item(o).as_ref());
            return true;
        }
        if given.parent().is_none() {
            given.set_parent(Some(o));
        }
        if let Some(c) = content_item(o) {
            crate::handlers::belong(given, &c);
        }
        self.resources.borrow_mut().push(given.clone());
        true
    }

    fn complete(&self, o: &Obj) {
        for (axis, x) in AXES.iter().enumerate() {
            // A view goes to its start itself, once it has a header.
            let starts = self.content.get().is_some_and(|c| c.starts(o, axis));
            if !starts && !self.given.get()[axis] && o.num(x.before) != 0.0 {
                o.set(x.offset, o.num(x.origin) - o.num(x.before));
            }
        }
        (0..2).for_each(|axis| place(o, axis, o.num(AXES[axis].offset), true));
    }

    fn leaving(&self, o: &Obj) {
        cancel_delay(o);
        self.rebound.stop();
        self.frames.take();
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Flickable", &FLICKABLE)]);
}

#[test]
fn flickables_supply_item_anchor_lines() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
        Flickable { id: view; y: 30 }
        Item { id: header; anchors.bottom: view.top; height: 10 }
        property real position: header.y
    }",
    );
    assert_eq!(o.get_named("position").unwrap().number(), 20.);
}
