//! Dragging of what has a value: a Slider, a Dial and the two handles of a RangeSlider, one finger each.
use crate::{
    control::c,
    input::{DOWN, END, HOME, LEFT, RIGHT, UP},
    ranges::{self, DIAL, NODE, RANGE, SLIDER, base, dial, node, range, slider, value},
};
use dux_engine::{Obj, SigId, Slot, Value, qt_api};
use dux_quick::{
    focus,
    item::{self, item as i},
    scene,
};
use dux_scene::Point;
use std::cell::Cell;

/// What holds a value while a pointer has it.
#[derive(Default)]
pub(crate) struct Hold(Cell<Option<Held>>);

#[derive(Clone, Copy)]
struct Held {
    pointer: u64,
    from: Point,
    position: f64,
    /// A finger moves nothing before it has gone some way, for the views around.
    moving: bool,
}

/// The slider or dial, or one half of a range slider.
struct Part {
    of: Obj,
    part: Obj,
    slots: &'static Slots,
}

struct Slots {
    value: Slot,
    position: Slot,
    visual: Slot,
    pressed: Slot,
    handle: Slot,
    moved: SigId,
    step: Slot,
    snap: Slot,
    live: Slot,
    touch: Slot,
    vertical: Slot,
}

static ONE: Slots = Slots {
    value: value::VALUE,
    position: value::POSITION,
    visual: value::VISUAL,
    pressed: slider::PRESSED,
    handle: slider::HANDLE,
    moved: slider::MOVED,
    step: slider::STEP,
    snap: slider::SNAP,
    live: slider::LIVE,
    touch: slider::TOUCH,
    vertical: slider::VERTICAL,
};

static HALF: Slots = Slots {
    value: node::VALUE,
    position: node::POSITION,
    visual: node::VISUAL,
    pressed: node::PRESSED,
    handle: node::HANDLE,
    moved: node::MOVED,
    step: range::STEP,
    snap: range::SNAP,
    live: range::LIVE,
    touch: range::TOUCH,
    vertical: range::VERTICAL,
};

const SNAP_ALWAYS: f64 = 1.;
const SNAP_ON_RELEASE: f64 = 2.;

pub(crate) fn slides(o: &Obj) -> bool {
    o.is_class(&SLIDER) || o.is_class(&RANGE)
}

pub(crate) fn press(o: &Obj, pointer: u64, at: Point) {
    let Some(p) = Part::under(o, at) else { return };
    let touch = pointer != 0;
    if p.of.is_class(&RANGE)
        && o.num(i::FOCUS_POLICY) as u32 & focus::BY_CLICK != 0
        && let Some(handle) = p.handle()
    {
        focus::set(&handle, true, focus::OTHER);
    }
    p.hold(Some(Held { pointer, from: at, position: p.position(), moving: !touch }));
    if !touch {
        scene::set_keeps_grab(o, true);
    }
    p.part.set(p.slots.pressed, true);
    if !touch {
        p.follow(at, false);
    }
}

pub(crate) fn moved(o: &Obj, pointer: u64, at: Point) {
    let Some((p, mut held)) = Part::held_by(o, pointer) else { return };
    if !held.moving {
        if !p.is_beyond(held.from, at) {
            return;
        }
        held.moving = true;
        p.hold(Some(held));
        scene::set_keeps_grab(o, true);
    }
    p.follow(at, false);
}

pub(crate) fn released(o: &Obj, pointer: u64, at: Point) {
    let Some((p, held)) = Part::held_by(o, pointer) else { return };
    // Only a slider jumps to where it's tapped.
    if held.moving || !o.is_class(&DIAL) {
        p.follow(at, true);
    }
    p.let_go();
}

pub(crate) fn canceled(o: &Obj) {
    for p in Part::all(o).into_iter().filter(|p| p.held().is_some()) {
        p.let_go();
    }
}

pub(crate) fn key(o: &Obj, key: u32, pressed: bool) -> bool {
    let Some(p) = Part::focused(o) else { return false };
    if !pressed && o.is_class(&SLIDER) {
        p.part.set(p.slots.pressed, false);
        return false;
    }
    let vertical = o.flag(p.slots.vertical);
    let dial = o.is_class(&DIAL);
    let forward = match key {
        LEFT if dial || !vertical => o.flag(c::MIRRORED),
        RIGHT if dial || !vertical => !o.flag(c::MIRRORED),
        UP if dial || vertical => true,
        DOWN if dial || vertical => false,
        HOME | END if dial => key == END,
        _ => return false,
    };
    if !pressed {
        p.part.set(p.slots.pressed, false);
        return false;
    }
    p.part.set(p.slots.pressed, true);
    let before = p.part.num(p.slots.value);
    match key {
        HOME => o.set(value::VALUE, o.num(base::FROM)),
        END => o.set(value::VALUE, o.num(base::TO)),
        _ => p.step(if forward { 1. } else { -1. }),
    }
    if p.part.num(p.slots.value) != before {
        p.part.emit(p.slots.moved, &[]);
    }
    true
}

/// The focus of a range slider is always that of one of its handles, the first to begin with.
pub(crate) fn handle_set(o: &Obj, node: &Obj, handle: &Obj) {
    item::set_parent_item(handle, Some(o));
    handle.set(i::ACTIVE_FOCUS_ON_TAB, true);
    if o.group(range::FIRST).as_ref() != Some(node) {
        return;
    }
    focus::set(handle, true, focus::OTHER);
    // Tab goes from the first to the second, whichever is set first.
    if let Some(second) = Part::half(o, range::SECOND).handle() {
        item::set_parent_item(&second, None);
        item::set_parent_item(&second, Some(o));
    }
}

impl Part {
    fn whole(o: &Obj) -> Self {
        Self { of: o.clone(), part: o.clone(), slots: &ONE }
    }

    fn half(o: &Obj, which: Slot) -> Self {
        Self { of: o.clone(), part: o.group(which).unwrap(), slots: &HALF }
    }

    fn all(o: &Obj) -> Vec<Self> {
        if !o.is_class(&RANGE) {
            return vec![Self::whole(o)];
        }
        vec![Self::half(o, range::FIRST), Self::half(o, range::SECOND)]
    }

    fn held_by(o: &Obj, pointer: u64) -> Option<(Self, Held)> {
        Self::all(o).into_iter().find_map(|p| {
            let held = p.held().filter(|h| h.pointer == pointer)?;
            Some((p, held))
        })
    }

    fn focused(o: &Obj) -> Option<Self> {
        let mut all = Self::all(o);
        let at = all.iter().position(|p| p.handle().is_some_and(|h| h.flag(i::ACTIVE_FOCUS))).unwrap_or(0);
        Some(all.swap_remove(at))
    }

    /// The part a press is for: the handle under it, or else the nearest that no other finger has.
    fn under(o: &Obj, at: Point) -> Option<Self> {
        let mut free: Vec<Self> = Self::all(o).into_iter().filter(|p| p.held().is_none()).collect();
        if free.len() < 2 {
            return free.pop();
        }
        let second = free.pop()?;
        let first = free.pop()?;
        let (Some(a), Some(b)) = (first.handle(), second.handle()) else { return Some(first) };
        let is_on = |h: &Obj| item::contains(h, within(o, h, at));
        match (is_on(&a), is_on(&b)) {
            (_, true) => return Some(second),
            (true, false) => return Some(first),
            _ => {}
        }
        let vertical = o.flag(range::VERTICAL);
        let from = |h: &Obj| {
            let middle = within(h, o, Point::new(h.num(i::WIDTH) / 2., h.num(i::HEIGHT) / 2.));
            if vertical { at.y - middle.y } else { at.x - middle.x }
        };
        let (a, b) = (from(&a), from(&b));
        let inverted = vertical || o.flag(c::MIRRORED);
        // Where both are in the same place, the one that can go there.
        let first_is_nearer = a.abs() < b.abs() || a == b && (a < 0.) != inverted;
        Some(if first_is_nearer { first } else { second })
    }

    fn held(&self) -> Option<Held> {
        ranges::hold(&self.part).0.get()
    }

    fn hold(&self, held: Option<Held>) {
        ranges::hold(&self.part).0.set(held)
    }

    fn let_go(&self) {
        self.hold(None);
        if Self::all(&self.of).iter().all(|p| p.held().is_none()) {
            scene::set_keeps_grab(&self.of, false);
        }
        self.part.set(self.slots.pressed, false);
    }

    fn handle(&self) -> Option<Obj> {
        self.part.obj(self.slots.handle)
    }

    fn position(&self) -> f64 {
        self.part.num(self.slots.position)
    }

    fn step(&self, by: f64) {
        if self.part.is_class(&NODE) { ranges::node_step(&self.part, by) } else { ranges::step(&self.part, by) }
    }

    fn is_beyond(&self, from: Point, at: Point) -> bool {
        let o = &self.of;
        let own = o.num(self.slots.touch);
        let limit = if own >= 0. { own } else { qt_api::drag_distance(o.engine()) };
        let (x, y) = ((at.x - from.x).abs() > limit, (at.y - from.y).abs() > limit);
        if !o.is_class(&DIAL) {
            return if o.flag(self.slots.vertical) { y } else { x };
        }
        match o.num(dial::INPUT) as u32 {
            HORIZONTAL => x,
            VERTICAL => y,
            _ => x || y,
        }
    }

    fn follow(&self, at: Point, end: bool) {
        let o = &self.of;
        let before = self.position();
        let turned = o.is_class(&DIAL).then(|| self.turned(at));
        let asked = match turned {
            Some(Turned::To(p) | Turned::Refused(p)) => p,
            None => self.along(at),
        };
        let snap = o.num(self.slots.snap);
        let step = o.num(self.slots.step);
        let snapped = if snap == SNAP_ALWAYS || end && snap == SNAP_ON_RELEASE { step } else { 0. };
        let asked = ranges::position(o, ranges::at(o, asked, snapped));
        let to = if matches!(turned, Some(Turned::Refused(_))) { before } else { self.limited(asked) };
        if turned.is_some() && o.flag(dial::WRAP) && (to - before).abs() > 0.5 {
            o.emit(dial::WRAPPED, &[f64::from(to > before).into()]);
        }
        if end || o.flag(self.slots.live) {
            let step = if turned.is_some() { snapped } else { step };
            self.part.set(self.slots.value, ranges::at(o, to, step));
        }
        self.place(to);
        // At the end a dial tells of a turn beyond its ends too.
        if to != before || end && turned.is_some() && asked != before {
            self.part.emit(self.slots.moved, &[]);
        }
    }

    fn place(&self, to: f64) {
        let o = &self.of;
        let visual = if self.is_inverted() { 1. - to } else { to };
        let mut all: Vec<(Slot, Value)> = vec![(self.slots.position, to.into()), (self.slots.visual, visual.into())];
        if o.is_class(&DIAL) {
            all.push((dial::ANGLE, ranges::angle(o, to).into()));
        }
        self.part.set_together(&all);
        item::update(o);
    }

    fn is_inverted(&self) -> bool {
        self.of.flag(self.slots.vertical) || self.of.flag(c::MIRRORED)
    }

    fn limited(&self, to: f64) -> f64 {
        let o = &self.of;
        let to = to.clamp(0., 1.);
        if !o.is_class(&RANGE) || o.flag(range::CROSS) {
            return to;
        }
        let first = o.group(range::FIRST).unwrap();
        if self.part == first {
            to.min(o.group(range::SECOND).unwrap().num(node::POSITION))
        } else {
            to.max(first.num(node::POSITION))
        }
    }

    fn along(&self, at: Point) -> f64 {
        let o = &self.of;
        let vertical = o.flag(self.slots.vertical);
        let size = self.handle().map_or(0., |h| h.num(if vertical { i::HEIGHT } else { i::WIDTH }));
        let (at, length) = if vertical {
            (at.y - o.num(c::TOP), o.num(c::AVAILABLE_H))
        } else {
            (at.x - o.num(c::LEFT), o.num(c::AVAILABLE_W))
        };
        let p = ((at - size / 2.) / (length - size).max(1.)).clamp(0., 1.);
        if self.is_inverted() { 1. - p } else { p }
    }

    fn turned(&self, at: Point) -> Turned {
        let o = &self.of;
        let held = self.held().unwrap();
        let (w, h) = (o.num(i::WIDTH), o.num(i::HEIGHT));
        match o.num(dial::INPUT) as u32 {
            HORIZONTAL => return Turned::To((held.position + (at.x - held.from.x) / (2. * w)).clamp(0., 1.)),
            VERTICAL => return Turned::To((held.position + (held.from.y - at.y) / (2. * h)).clamp(0., 1.)),
            _ => {}
        }
        let (start, end) = (o.num(dial::START), o.num(dial::END));
        let position = self.position();
        let angle = (at.x - w / 2.).atan2(h / 2. - at.y).to_degrees();
        let wraps = o.flag(dial::WRAP);
        let near = if wraps { (start + end) / 2. } else { ranges::angle(o, position) };
        let angle = angle - 360. * ((angle - near - 180.) / 360.).ceil();
        let to = (angle - start) / (end - start);
        // It isn't let through between its ends.
        if !wraps && (to.clamp(0., 1.) - position).abs() > 0.5 { Turned::Refused(to) } else { Turned::To(to) }
    }
}

fn within(from: &Obj, to: &Obj, at: Point) -> Point {
    item::map(from, Some(to)).map_or(at, |m| m.map(at))
}

const HORIZONTAL: u32 = 1;
const VERTICAL: u32 = 2;

/// The position a circular move asks for, which may be beyond the ends.
#[derive(Clone, Copy)]
enum Turned {
    To(f64),
    Refused(f64),
}
