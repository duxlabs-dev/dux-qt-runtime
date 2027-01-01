//! What the views need of `Flickable`. The one place that knows how it is made.

use std::cell::Cell;

use dux_engine::{Obj, Slot, Value};
use dux_scene::KeyEvent;

use crate::flick::Bounds;
pub use crate::flickable::FLICKABLE;
use crate::flickable::{self, Content, flickable as f};
use crate::item;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Axis {
    X,
    #[default]
    Y,
}

impl Axis {
    pub fn other(self) -> Self {
        if self == Self::X { Self::Y } else { Self::X }
    }
}

/// What a derived type decides about scrolling.
pub trait Scroll {
    /// The offsets it can rest between, with these margins. `None` leaves the axis to the content's size.
    fn bounds(&self, o: &Obj, axis: Axis, margins: [f64; 2]) -> Option<Bounds>;
    /// What `originX` or `originY` says, where [`Self::bounds`] gives something.
    fn origin(&self, o: &Obj, axis: Axis) -> Option<f64>;
    /// Where a movement comes to rest that began at `from` and would end at `to`.
    fn snap(&self, o: &Obj, axis: Axis, from: f64, to: f64) -> Option<f64>;
    fn places(&self, o: &Obj) -> bool;
    /// Whether `returnToBounds()` is there at once.
    fn returns_at_once(&self, o: &Obj, axis: Axis) -> bool;
    /// Whether it goes to its start itself, or has no use for the margins of an axis.
    fn starts(&self, o: &Obj, axis: Axis) -> bool;
    fn moved(&self, o: &Obj, axis: Axis);
    /// Goes back between the bounds at once.
    fn returns(&self, o: &Obj) -> bool;
    /// Code or bindings gave a new offset.
    fn placed(&self, o: &Obj);
    /// `true` takes the key.
    fn key(&self, o: &Obj, e: &KeyEvent) -> bool;
    fn track<'a>(&self, o: &'a Obj) -> &'a Track;
}

/// What is kept with each view.
#[derive(Default)]
pub struct Track {
    offsets: Cell<[f64; 2]>,
    /// The view itself moves.
    moving: Cell<bool>,
}

impl Track {
    /// A write from outside gives the view the offset along `axis` that it has. Of every write of a property this runs
    /// first, so the rest is only looked at for an offset.
    pub fn is_given_again(&self, o: &Obj, slot: Slot, value: &Value, axis: impl FnOnce() -> Axis) -> bool {
        matches!(slot, f::CONTENT_X | f::CONTENT_Y)
            && !self.moving.get()
            && value.number() == o.num(slot)
            && !is_moving(o)
            && slot == slots(axis())[0]
    }
}

/// Hands on what Flickable asks of any [`Scroll`].
pub struct Bridge<S>(pub S);

impl<S: Scroll> Bridge<S> {
    fn tell(&self, o: &Obj, axis: Axis) {
        let track = self.0.track(o);
        let (now, i) = (offset(o, axis), axis as usize);
        let mut all = track.offsets.get();
        if all[i] == now {
            return;
        }
        all[i] = now;
        track.offsets.set(all);
        if !track.moving.get() && !is_moving(o) {
            self.0.placed(o);
        }
        self.0.moved(o, axis);
    }
}

impl<S: Scroll> Content for Bridge<S> {
    fn bounds(&self, o: &Obj, axis: usize) -> Option<Bounds> {
        let axis = Axis::from(axis);
        self.0.bounds(o, axis, margins(o, axis)).or_else(|| {
            // Rows have all of the view across, and stay where the view put them.
            let now = offset(o, axis);
            (o.num(slots(axis)[1]) < 0.0).then_some(Bounds { min: now, max: now })
        })
    }

    fn reach(&self, o: &Obj, axis: usize) -> Option<Bounds> {
        let axis = Axis::from(axis);
        self.0.bounds(o, axis, margins(o, axis))
    }

    fn snap(&self, o: &Obj, axis: usize, from: f64, projected: f64) -> Option<f64> {
        self.0.snap(o, Axis::from(axis), from, projected)
    }

    fn places(&self, o: &Obj) -> bool {
        self.0.places(o)
    }

    fn returns_at_once(&self, o: &Obj, axis: usize) -> bool {
        self.0.returns_at_once(o, Axis::from(axis))
    }

    fn starts(&self, o: &Obj, axis: usize) -> bool {
        self.0.starts(o, Axis::from(axis))
    }

    fn returns(&self, o: &Obj) -> bool {
        self.0.returns(o)
    }

    fn moved(&self, o: &Obj) {
        self.tell(o, Axis::X);
        self.tell(o, Axis::Y);
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        self.0.key(o, e)
    }
}

impl From<usize> for Axis {
    fn from(n: usize) -> Self {
        if n == 0 { Self::X } else { Self::Y }
    }
}

/// For `Native::begin`.
pub fn set_scroll(o: &Obj, s: &'static dyn Content) {
    flickable::set_content(o, s);
}

pub fn content(o: &Obj) -> Obj {
    flickable::content_item(o).expect("made with the Flickable")
}

fn slots(axis: Axis) -> [Slot; 5] {
    match axis {
        Axis::X => [f::CONTENT_X, f::CONTENT_WIDTH, f::LEFT_MARGIN, f::RIGHT_MARGIN, f::ORIGIN_X],
        Axis::Y => [f::CONTENT_Y, f::CONTENT_HEIGHT, f::TOP_MARGIN, f::BOTTOM_MARGIN, f::ORIGIN_Y],
    }
}

pub fn viewport(o: &Obj, axis: Axis) -> f64 {
    o.num(if axis == Axis::X { item::item::WIDTH } else { item::item::HEIGHT })
}

pub fn offset(o: &Obj, axis: Axis) -> f64 {
    o.num(slots(axis)[0])
}

pub fn is_margin(slot: Slot) -> bool {
    [f::TOP_MARGIN, f::BOTTOM_MARGIN, f::LEFT_MARGIN, f::RIGHT_MARGIN].contains(&slot)
}

/// The space before and after the content.
pub fn margins(o: &Obj, axis: Axis) -> [f64; 2] {
    let [_, _, before, after, _] = slots(axis);
    [o.num(before), o.num(after)]
}

/// Goes to an offset and stops there.
pub fn move_to(o: &Obj, track: &Track, axis: Axis, to: f64) {
    let moving = track.moving.replace(true);
    o.set(slots(axis)[0], to);
    track.moving.set(moving);
}

/// Programmatic positioning can use both Flickable margins.
pub fn bounded(o: &Obj, axis: Axis, to: f64) -> f64 {
    flickable::bounds(o, axis as usize).clamp(to)
}

/// Back between the bounds.
pub fn settle(o: &Obj, track: &Track, axis: Axis) {
    let now = offset(o, axis);
    let to = bounded(o, axis, now);
    if to != now {
        move_to(o, track, axis, to);
    }
}

/// The user drags the content, or it still moves from that.
pub fn is_moving(o: &Obj) -> bool {
    o.flag(f::MOVING)
}

/// The way the pointer moves the content.
pub fn set_direction(o: &Obj, axis: Axis) {
    o.set(f::FLICKABLE_DIRECTION, if axis == Axis::X { 1.0 } else { 2.0 });
}

pub fn set_content_size(o: &Obj, track: &Track, axis: Axis, size: f64) {
    let moving = track.moving.replace(true);
    o.set(slots(axis)[1], size);
    track.moving.set(moving);
}

pub fn content_size(o: &Obj, axis: Axis) -> f64 {
    o.num(slots(axis)[1])
}

/// The content has another size along `axis`, and may begin elsewhere. Nobody hears of one without the other: a scroll
/// bar would take the offset for one far out of the content, and move the view.
pub fn resize(o: &Obj, track: &Track, scroll: &dyn Scroll, axis: Axis, size: f64, settles: bool) {
    let moving = track.moving.replace(true);
    let [_, content, _, _, origin] = slots(axis);
    match scroll.origin(o, axis) {
        Some(at) => o.set_together(&[(origin, at.into()), (content, size.into())]),
        None => o.set(content, size),
    }
    track.moving.set(moving);
    refresh(o, track, scroll, settles);
}

/// The bounds may have changed. `settles` brings the offset back between them.
pub fn refresh(o: &Obj, track: &Track, scroll: &dyn Scroll, settles: bool) {
    let moving = track.moving.replace(true);
    for axis in [Axis::X, Axis::Y] {
        if let Some(at) = scroll.origin(o, axis) {
            o.set(slots(axis)[4], at);
        }
        flickable::bounds_changed(o, axis as usize, settles);
    }
    track.moving.set(moving);
}
