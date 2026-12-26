//! `Item.anchors`: which lines an item keeps to, and following them.

use smallvec::SmallVec;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use dux_engine::{Obj, Slot, Value, WeakObj, class};
use dux_scene::{Insets, Point, Rect};

use crate::anchors::{Anchor, Options, center, half, solve};
use crate::item::{self, Change, is_item, item as i, parent_item};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Edge {
    Left,
    Right,
    HorizontalCenter,
    Top,
    Bottom,
    VerticalCenter,
    Baseline,
}

class! {
    pub ANCHORS "QQuickAnchors", mod anchors {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Group);
        props {
            LEFT "left": Ty::Edge, flag::RESET | flag::FINAL;
            RIGHT "right": Ty::Edge, flag::RESET | flag::FINAL;
            HORIZONTAL_CENTER "horizontalCenter": Ty::Edge, flag::RESET | flag::FINAL;
            TOP "top": Ty::Edge, flag::RESET | flag::FINAL;
            BOTTOM "bottom": Ty::Edge, flag::RESET | flag::FINAL;
            VERTICAL_CENTER "verticalCenter": Ty::Edge, flag::RESET | flag::FINAL;
            BASELINE "baseline": Ty::Edge, flag::RESET | flag::FINAL;
            MARGINS "margins": Ty::Real, flag::FINAL;
            LEFT_MARGIN "leftMargin": Ty::Real, flag::RESET | flag::FINAL;
            RIGHT_MARGIN "rightMargin": Ty::Real, flag::RESET | flag::FINAL;
            TOP_MARGIN "topMargin": Ty::Real, flag::RESET | flag::FINAL;
            BOTTOM_MARGIN "bottomMargin": Ty::Real, flag::RESET | flag::FINAL;
            HORIZONTAL_CENTER_OFFSET "horizontalCenterOffset": Ty::Real, flag::FINAL;
            VERTICAL_CENTER_OFFSET "verticalCenterOffset": Ty::Real, flag::FINAL;
            BASELINE_OFFSET "baselineOffset": Ty::Real, flag::FINAL;
            FILL "fill": Ty::Object("Item"), flag::RESET | flag::FINAL;
            CENTER_IN "centerIn": Ty::Object("Item"), flag::RESET | flag::FINAL;
            ALIGN_WHEN_CENTERED "alignWhenCentered": Ty::Bool, flag::FINAL => Def::Bool(true);
        }
    }
}

/// The lines in the order the first of too many is named in.
const LINES: [Slot; 7] = [
    anchors::LEFT,
    anchors::RIGHT,
    anchors::HORIZONTAL_CENTER,
    anchors::TOP,
    anchors::BOTTOM,
    anchors::VERTICAL_CENTER,
    anchors::BASELINE,
];
pub(crate) const HORIZONTAL: u8 = 1;
pub(crate) const VERTICAL: u8 = 2;
pub(crate) const BOTH: u8 = HORIZONTAL | VERTICAL;
const MARGINS: [Slot; 4] = [anchors::LEFT_MARGIN, anchors::RIGHT_MARGIN, anchors::TOP_MARGIN, anchors::BOTTOM_MARGIN];

#[derive(Default)]
pub(crate) struct AnchorState {
    fields: Fields,
    /// Most items use only fill or centerIn. Reading every unset line and offset
    /// on each geometry change would also allocate storage for all of them.
    used: Cell<u32>,
    ready: Cell<bool>,
    pending: Cell<bool>,
    /// set_together publishes both dimensions before either notification.
    parent_size: Cell<Known>,
    /// The size the last solution went by, where it did, or gave to fill something.
    solved_for: Cell<Known>,
    /// Where `fill` put it.
    filled_at: Cell<Known>,
    solves: Cell<u32>,
    /// Which margins don't follow `margins`.
    own: Cell<[bool; 4]>,
    following: Cell<bool>,
    updating: Cell<u8>,
    // The axis not being written: a new width can give a text another height, which must be placed again.
    crossing: Cell<u8>,
    animating: Cell<bool>,
    targets: RefCell<SmallVec<[WeakObj; 2]>>,
}

/// A width and a height, each NaN when nothing is known of it.
#[derive(Clone, Copy)]
struct Known(f64, f64);

impl Default for Known {
    fn default() -> Self {
        Self(f64::NAN, f64::NAN)
    }
}

/// What an anchor's property can hold, in less room than any value takes.
enum Given {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    Edge(WeakObj, u8),
    Object(Obj),
}

impl From<Value> for Given {
    fn from(v: Value) -> Self {
        match v {
            Value::Null => Self::Null,
            Value::Bool(b) => Self::Bool(b),
            Value::Number(n) => Self::Number(n),
            Value::Edge(o, e) => Self::Edge(o, e),
            Value::Object(o) => Self::Object(o),
            v => {
                debug_assert!(matches!(v, Value::Undefined), "no anchor takes {v:?}");
                Self::Undefined
            }
        }
    }
}

impl From<&Given> for Value {
    fn from(g: &Given) -> Self {
        match g {
            Given::Undefined => Self::Undefined,
            Given::Null => Self::Null,
            Given::Bool(b) => Self::Bool(*b),
            Given::Number(n) => Self::Number(*n),
            Given::Edge(o, e) => Self::Edge(o.clone(), *e),
            Given::Object(o) => Self::Object(o.clone()),
        }
    }
}

// The solver and its subscriptions belong to the item. Most anchors are
// only assigned to, so store the few fields written and promote on a read.
#[derive(Default)]
struct Fields {
    // The low bits count the values before a slot. This includes
    // quiet writes made before the corresponding changed notification.
    present: Cell<u32>,
    values: RefCell<SmallVec<[Given; 4]>>,
    group: OnceCell<WeakObj>,
}

impl Fields {
    fn object(&self) -> Option<Obj> {
        self.group.get()?.upgrade()
    }

    fn get(&self, slot: Slot) -> Value {
        if let Some(g) = self.object() {
            return g.get(slot);
        }
        if let Some(v) = self.here(slot, |g| Value::from(g)) {
            return v;
        }
        match slot {
            anchors::FILL | anchors::CENTER_IN => Value::Null,
            anchors::ALIGN_WHEN_CENTERED => Value::Bool(true),
            anchors::MARGINS..=anchors::BASELINE_OFFSET => Value::Number(0.),
            _ => Value::Undefined,
        }
    }

    fn set_quiet(&self, slot: Slot, value: impl Into<Value>) {
        if let Some(g) = self.object() {
            g.set_quiet(slot, value);
            return;
        }
        let bit = 1u32 << slot;
        let mask = self.present.get();
        let at = (mask & (bit - 1)).count_ones() as usize;
        if mask & bit != 0 {
            self.values.borrow_mut()[at] = value.into().into();
        } else {
            self.values.borrow_mut().insert(at, value.into().into());
            self.present.set(mask | bit);
        }
    }

    /// What is here for it. An object of its own has everything.
    fn here<T>(&self, slot: Slot, f: impl FnOnce(&Given) -> T) -> Option<T> {
        let bit = 1u32 << slot;
        let mask = self.present.get();
        (mask & bit != 0).then(|| f(&self.values.borrow()[(mask & (bit - 1)).count_ones() as usize]))
    }

    fn obj(&self, slot: Slot) -> Option<Obj> {
        match self.here(slot, |g| match g {
            Given::Object(o) if !o.is_destroyed() => Some(o.clone()),
            _ => None,
        }) {
            Some(o) => o,
            None => self.get(slot).as_object(),
        }
    }
    fn num(&self, slot: Slot) -> f64 {
        match self.here(slot, |g| if let Given::Number(n) = g { *n } else { 0. }) {
            Some(n) => n,
            None => self.get(slot).number(),
        }
    }
    fn flag(&self, slot: Slot) -> bool {
        matches!(self.get(slot), Value::Bool(true))
    }
}

fn state(o: &Obj) -> &AnchorState {
    item::state(o).anchors(o.is_complete())
}

pub(crate) fn init_field(o: &Obj, field: dux_engine::Atom, value: &Value) -> bool {
    let name = field.str();
    let Some(slot) = ANCHORS.props.iter().position(|p| p.name == &*name) else {
        return false;
    };
    // Resets, coercions and diagnostics go through the ordinary group.
    match (slot, value) {
        (anchors::FILL | anchors::CENTER_IN, Value::Object(t)) if is_item(t) => {}
        (anchors::FILL | anchors::CENTER_IN, Value::Null)
        | (anchors::MARGINS..=anchors::BASELINE_OFFSET, Value::Number(_))
        | (anchors::ALIGN_WHEN_CENTERED, Value::Bool(_)) => {}
        (anchors::LEFT..=anchors::BASELINE, Value::Edge(_, edge))
            if (slot <= anchors::HORIZONTAL_CENTER) == (*edge < Edge::Top as u8) => {}
        _ => return false,
    }
    let s = state(o);
    if let Some(next) = s.filter(o, slot, value.clone())
        && !s.fields.get(slot).same(&next)
    {
        s.fields.set_quiet(slot, next);
        s.changed(o, slot);
    }
    true
}

struct Group;
impl dux_engine::Native for Group {
    fn renew(&mut self) -> bool {
        true
    }

    fn adopted(&self, a: &Obj, parent: &Obj) {
        let f = &state(parent).fields;
        let mut mask = f.present.take();
        for value in f.values.take() {
            let slot = mask.trailing_zeros() as Slot;
            mask &= mask - 1;
            a.set_quiet(slot, Value::from(&value));
        }
        let _ = f.group.set(a.downgrade());
    }
    fn filter(&self, a: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let o = a.parent()?;
        state(&o).filter(&o, slot, value)
    }
    fn changed(&self, a: &Obj, slot: Slot, _: &Value) {
        if let Some(o) = a.parent() {
            state(&o).changed(&o, slot);
        }
    }
    fn reset(&self, a: &Obj, slot: Slot) -> bool {
        a.parent().is_some_and(|o| state(&o).reset(a, slot))
    }
}

impl AnchorState {
    pub(crate) fn starts(&self, complete: bool) {
        self.ready.set(complete);
    }

    /// As new, but for the room of its lists.
    pub(crate) fn renew(&mut self) {
        let (mut targets, mut values) = (self.targets.take(), self.fields.values.take());
        targets.clear();
        values.clear();
        let fields = Fields { values: RefCell::new(values), ..Fields::default() };
        *self = Self { targets: RefCell::new(targets), fields, ..Self::default() };
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if o.is_complete() && !allowed(o, slot, &value) {
            return None;
        }
        if let Some(at) = MARGINS.iter().position(|m| *m == slot)
            && !self.following.get()
        {
            item::set_own(&self.own, at, true);
        }
        Some(value)
    }

    fn changed(&self, o: &Obj, slot: Slot) {
        let a = &self.fields;
        self.used.set(self.used.get() | (1 << slot));
        if slot == anchors::MARGINS {
            // All inherited margins are visible together when the first
            // geometry handler runs. Explicit edge margins stay untouched.
            let to = a.num(slot);
            let mut changed = SmallVec::<[Slot; 4]>::new();
            for (m, own) in MARGINS.into_iter().zip(self.own.get()) {
                if !own && a.object().map_or_else(|| a.num(m), |g| g.stored_num(m)) != to {
                    self.used.set(self.used.get() | (1 << m));
                    a.set_quiet(m, Value::Number(to));
                    changed.push(m);
                }
            }
            if !changed.is_empty() && self.ready.get() {
                self.apply(o, true);
            }
            for m in changed {
                if let Some(g) = a.object() {
                    g.announce(m);
                }
            }
            return;
        }
        // As in Qt, the next change of a geometry goes by it.
        if slot == anchors::ALIGN_WHEN_CENTERED {
            return;
        }
        if LINES.contains(&slot) {
            // Lines of both directions don't meet.
            if let Value::Edge(_, e) = a.get(slot) {
                let across = matches!(slot, anchors::LEFT | anchors::RIGHT | anchors::HORIZONTAL_CENTER);
                if across != (e < Edge::Top as u8) {
                    let what = if across { "horizontal edge to a vertical" } else { "vertical edge to a horizontal" };
                    o.warn(&format!("Cannot anchor a {what} edge."));
                    a.set_quiet(slot, Value::Undefined);
                }
            }
        }
        // The used mask records the initial declarations. Subscribe once,
        // after ids, targets and the initial state have all been installed.
        if !self.ready.get() {
            return;
        }
        if LINES.contains(&slot) || matches!(slot, anchors::FILL | anchors::CENTER_IN) {
            self.follow(o);
        }
        self.update(o);
    }

    fn reset(&self, a: &Obj, slot: Slot) -> bool {
        let Some(at) = MARGINS.iter().position(|m| *m == slot) else { return false };
        item::set_own(&self.own, at, false);
        self.following.set(true);
        a.set(slot, a.num(anchors::MARGINS));
        self.following.set(false);
        true
    }

    pub(crate) fn clear(&self, o: &Obj) {
        self.let_go(o);
        self.fields.present.set(0);
        self.fields.values.take();
    }
}

pub(crate) fn target_changed(weak: &WeakObj, t: &Obj, c: Change) {
    // During bulk retirement the target may leave before its dependents.
    // Only anchors outside that ownership tree still need to react.
    let Some(o) = weak.upgrade().filter(|a| !a.is_ending()) else { return };
    let s = state(&o);
    // Native helpers such as Flickable.contentItem can live without a QML completion phase.
    if matches!(c, Change::Geometry(_) | Change::Baseline) && !t.is_complete() && t.ctx().is_some() {
        s.parent_size.take();
        s.pending.set(true);
        item::defer_anchors(t);
        return;
    }
    let matters = match c {
        // Where the parent itself is doesn't matter to what is in it.
        Change::Geometry(old) if parent_item(&o).as_ref() == Some(t) => {
            let now = item::local_rect(t);
            (now.w, now.h) != (old.w, old.h)
                && (s.targets.borrow().len() != 1 || {
                    let Known(w, h) = s.parent_size.replace(Known(now.w, now.h));
                    (now.w, now.h) != (w, h)
                })
        }
        Change::Geometry(_) | Change::Baseline => {
            s.parent_size.take();
            true
        }
        Change::Destroyed => {
            s.forget(t);
            false
        }
        _ => false,
    };
    if matters && o.is_complete() {
        s.update(&o);
    }
}

pub(crate) fn settle_target(weak: &WeakObj) {
    if let Some(o) = weak.upgrade().filter(|a| !a.is_ending())
        && let s = state(&o)
        && s.pending.take()
    {
        s.update(&o);
    }
}

impl AnchorState {
    fn used(&self, slot: Slot) -> bool {
        self.used.get() & (1 << slot) != 0
    }

    fn lines(&self) -> impl Iterator<Item = Slot> {
        LINES.into_iter().filter(|&l| self.used(l))
    }

    fn let_go(&self, o: &Obj) {
        for t in self.targets.take() {
            if let Some(t) = t.upgrade().filter(|t| !t.is_ending()) {
                item::unwatch_anchors(&t, o);
            }
        }
    }

    /// Listens to all the items the anchors name.
    fn follow(&self, o: &Obj) {
        let a = &self.fields;
        // Remember which axes of each sibling can move a line. A row's
        // labels often follow a sibling horizontally and their parent
        // vertically. A height change in the sibling cannot move them.
        let mut wanted = SmallVec::<[(Obj, u8); 2]>::new();
        let mut want = |t: Option<Obj>, axis| {
            if let Some(t) = t.filter(|t| is_item(t) && t != o) {
                if let Some((_, axes)) = wanted.iter_mut().find(|(w, _)| *w == t) {
                    *axes |= axis;
                } else {
                    wanted.push((t, axis));
                }
            }
        };
        for l in self.lines() {
            if let Value::Edge(t, e) = a.get(l) {
                want(t.upgrade(), if e < Edge::Top as u8 { HORIZONTAL } else { VERTICAL });
            }
        }
        for slot in [anchors::FILL, anchors::CENTER_IN] {
            if self.used(slot) {
                want(a.obj(slot), BOTH);
            }
        }
        let now = self.targets.borrow();
        if now.len() == wanted.len() && now.iter().zip(&wanted).all(|(t, (w, _))| t.is(w)) {
            // Replacing a line on the same target preserves listener order.
            for (t, axes) in &wanted {
                item::update_watch_axes(t, o, *axes);
            }
            return;
        }
        drop(now);
        self.parent_size.take();
        self.let_go(o);
        for (t, axes) in wanted {
            item::observe(&t, item::Watch::Anchors(o.downgrade(), axes));
            self.targets.borrow_mut().push(t.downgrade());
        }
    }

    pub(crate) fn moved(&self, o: &Obj, slot: Slot, axis: u8) {
        if !o.is_complete() || (self.updating.get() != 0 && self.crossing.get() != axis && !self.left_fill(o, slot)) {
            return;
        }
        let lines = if axis == HORIZONTAL { &LINES[..3] } else { &LINES[3..] };
        if self.used(anchors::FILL) || self.used(anchors::CENTER_IN) || lines.iter().any(|&l| self.used(l)) {
            self.update(o);
        }
    }

    fn fills(&self, r: Rect) {
        self.solved_for.set(Known(r.w, r.h));
        self.filled_at.set(Known(r.x, r.y));
    }

    /// Whether the item has just left the box `fill` is giving it, as its own binding of its height to its width does.
    fn left_fill(&self, o: &Obj, slot: Slot) -> bool {
        let (Known(x, y), Known(w, h)) = (self.filled_at.get(), self.solved_for.get());
        let given = match slot {
            i::X => x,
            i::Y => y,
            i::WIDTH => w,
            _ => h,
        };
        self.used(anchors::FILL) && !given.is_nan() && given != o.num(slot)
    }

    fn forget(&self, t: &Obj) {
        let a = &self.fields;
        for l in self.lines() {
            if matches!(a.get(l), Value::Edge(e, _) if e.is(t)) {
                a.set_quiet(l, Value::Undefined);
            }
        }
        for s in [anchors::FILL, anchors::CENTER_IN] {
            if a.obj(s).as_ref() == Some(t) {
                a.set_quiet(s, Value::Null);
            }
        }
    }

    /// The box of a target in the coordinates of the item's parent. A target that has become a stranger since it was
    /// set has none, and Qt says nothing of it.
    fn target(o: &Obj, t: &Obj) -> Option<Rect> {
        let parent = parent_item(o);
        if parent.as_ref() == Some(t) {
            return Some(item::local_rect(t));
        }
        (parent.is_some() && parent_item(t) == parent).then(|| item::geometry(t))
    }

    fn update(&self, o: &Obj) {
        self.apply(o, false);
    }

    fn apply(&self, o: &Obj, margins: bool) {
        let a = &self.fields;
        if !self.ready.get() || self.animating.get() {
            return;
        }
        if self.updating.get() >= 3 {
            let across = LINES[..3].iter().any(|l| matches!(a.get(*l), Value::Edge(..)));
            let what = match () {
                () if a.obj(anchors::FILL).is_some() => "fill",
                () if a.obj(anchors::CENTER_IN).is_some() => "centerIn",
                () if across => "horizontal anchor",
                () => "vertical anchor",
            };
            o.warn(&format!("Possible anchor loop detected on {what}."));
            return;
        }
        self.pending.set(false);
        self.solves.set(self.solves.get().wrapping_add(1));
        // Fill and centring without horizontal adjustments are independent
        // of layout direction. Avoid walking to the window on every resize.
        let mirror = (self.used(anchors::LEFT_MARGIN)
            || self.used(anchors::RIGHT_MARGIN)
            || self.used(anchors::HORIZONTAL_CENTER_OFFSET)
            || self.used(anchors::LEFT)
            || self.used(anchors::RIGHT)
            || self.used(anchors::HORIZONTAL_CENTER))
            && crate::attached::mirrored(o);
        let align = !self.used(anchors::ALIGN_WHEN_CENTERED) || a.flag(anchors::ALIGN_WHEN_CENTERED);
        // A single vertical centre only needs two heights. Avoid building
        // the general constraint list on every text or row height change.
        if self.used.get() == 1 << anchors::VERTICAL_CENTER
            && let Value::Edge(t, e) = a.get(anchors::VERTICAL_CENTER)
            && e == Edge::VerticalCenter as u8
            && let Some(t) = t.upgrade()
            && let Some(r) = Self::target(o, &t)
        {
            let y = center(r).y - half(o.num(i::HEIGHT), align);
            self.updating.set(self.updating.get() + 1);
            o.set_together(&[(i::Y, y.into())]);
            self.updating.set(self.updating.get() - 1);
            return;
        }
        let number = |slot| if self.used(slot) { a.num(slot) } else { 0. };
        let mut given = SmallVec::<[Anchor; 4]>::new();
        let (mut x, mut y, mut wide, mut high) = (0, 0, false, false);
        if self.used(anchors::FILL)
            && let Some(t) = a.obj(anchors::FILL)
        {
            // Qt still takes the size of a stranger.
            let r = Self::target(o, &t).unwrap_or_else(|| {
                let (at, size) = (item::geometry(o), item::geometry(&t));
                let left = number(if mirror { anchors::RIGHT_MARGIN } else { anchors::LEFT_MARGIN });
                let top = number(anchors::TOP_MARGIN);
                Rect { x: at.x - left, y: at.y - top, w: size.w, h: size.h }
            });
            if !MARGINS.iter().any(|&slot| self.used(slot)) {
                self.fills(r);
                self.updating.set(self.updating.get() + 1);
                item::set_geometry(o, r);
                self.updating.set(self.updating.get() - 1);
                return;
            }
            given.push(Anchor::Fill(r));
            (x, y, wide, high) = (1, 1, true, true);
        } else if self.used(anchors::CENTER_IN)
            && let Some(t) = a.obj(anchors::CENTER_IN)
        {
            let Some(r) = Self::target(o, &t) else { return };
            if !self.used(anchors::HORIZONTAL_CENTER_OFFSET) && !self.used(anchors::VERTICAL_CENTER_OFFSET) {
                let (at, own) = (center(r), item::local_rect(o));
                self.updating.set(self.updating.get() + 1);
                item::set_position(o, Point::new(at.x - half(own.w, align), at.y - half(own.h, align)));
                self.updating.set(self.updating.get() - 1);
                return;
            }
            given.push(Anchor::CenterIn(center(r)));
            (x, y) = (1, 1);
        } else {
            // Opposite edges usually name the same parent or sibling.
            let mut last: Option<(Obj, Rect)> = None;
            for l in self.lines() {
                let Value::Edge(t, e) = a.get(l) else { continue };
                let Some(t) = t.upgrade() else { continue };
                let r = match &last {
                    Some((target, r)) if *target == t => *r,
                    _ => {
                        let Some(r) = Self::target(o, &t) else { continue };
                        last = Some((t.clone(), r));
                        r
                    }
                };
                let mid = center(r);
                let e = if mirror && e < 2 { 1 - e } else { e };
                let l = match l {
                    anchors::LEFT if mirror => anchors::RIGHT,
                    anchors::RIGHT if mirror => anchors::LEFT,
                    _ => l,
                };
                let at = match e {
                    0 => r.x,
                    1 => r.right(),
                    2 => mid.x,
                    3 => r.y,
                    4 => r.bottom(),
                    5 => mid.y,
                    _ => r.y + item::baseline(&t),
                };
                given.push(match l {
                    anchors::LEFT => Anchor::Left(at),
                    anchors::RIGHT => Anchor::Right(at),
                    anchors::HORIZONTAL_CENTER => Anchor::HorizontalCenter(at),
                    anchors::TOP => Anchor::Top(at),
                    anchors::BOTTOM => Anchor::Bottom(at),
                    anchors::VERTICAL_CENTER => Anchor::VerticalCenter(at),
                    _ => Anchor::Baseline(at),
                });
                if matches!(l, anchors::LEFT | anchors::RIGHT | anchors::HORIZONTAL_CENTER) { x += 1 } else { y += 1 }
            }
            (wide, high) = (x > 1, y > 1);
        }
        if given.is_empty() {
            return;
        }
        // The solver replaces the origin on each constrained axis.
        // Only a single edge other than left/top needs the previous size.
        let need_width = x == 1
            && given.iter().any(|a| matches!(a, Anchor::Right(_) | Anchor::HorizontalCenter(_) | Anchor::CenterIn(_)));
        let need_height = y == 1
            && given.iter().any(|a| matches!(a, Anchor::Bottom(_) | Anchor::VerticalCenter(_) | Anchor::CenterIn(_)));
        let (width, height) = (need_width.then(|| o.num(i::WIDTH)), need_height.then(|| o.num(i::HEIGHT)));
        self.solved_for.set(Known(width.unwrap_or(f64::NAN), height.unwrap_or(f64::NAN)));
        self.filled_at.take();
        let r = solve(
            Rect::new(0., 0., width.unwrap_or(0.), height.unwrap_or(0.)),
            &given,
            Options {
                margins: Insets {
                    left: number(if mirror { anchors::RIGHT_MARGIN } else { anchors::LEFT_MARGIN }),
                    right: number(if mirror { anchors::LEFT_MARGIN } else { anchors::RIGHT_MARGIN }),
                    top: number(anchors::TOP_MARGIN),
                    bottom: number(anchors::BOTTOM_MARGIN),
                },
                center_offset: Point::new(
                    number(anchors::HORIZONTAL_CENTER_OFFSET) * if mirror { -1. } else { 1. },
                    number(anchors::VERTICAL_CENTER_OFFSET),
                ),
                baseline: item::baseline(o),
                baseline_offset: number(anchors::BASELINE_OFFSET),
                align_when_centered: align,
            },
        );
        if let Some(i) = r.first_rejected {
            o.warn(match given[i] {
                Anchor::Left(_) | Anchor::Right(_) | Anchor::HorizontalCenter(_) => {
                    "Cannot specify left, right, and horizontalCenter anchors at the same time."
                }
                Anchor::Baseline(_) => {
                    "Baseline anchor cannot be used in conjunction with top, bottom, or verticalCenter anchors."
                }
                _ => "Cannot specify top, bottom, and verticalCenter anchors at the same time.",
            });
        }
        if matches!(given.first(), Some(Anchor::Fill(_))) {
            self.fills(r.rect);
        }
        let mut to = SmallVec::<[(Slot, Value); 4]>::new();
        let mut put = |on: bool, slot, n: f64| {
            if on {
                to.push((slot, Value::Number(n)));
            }
        };
        put(x > 0, i::X, r.rect.x);
        put(y > 0, i::Y, r.rect.y);
        put(wide, i::WIDTH, r.rect.w);
        put(high, i::HEIGHT, r.rect.h);
        self.updating.set(self.updating.get() + 1);
        if margins && matches!(given.first(), Some(Anchor::Fill(_))) {
            // Qt moves a filled item before resizing it.
            o.set_together(&to[..2]);
            o.set_together(&to[2..]);
        } else if (wide || high) && !matches!(given.first(), Some(Anchor::Fill(_))) {
            // Between two edges Qt resizes first. What that sets off may anchor the item anew.
            let turn = self.solves.get();
            for (slot, other) in [(i::WIDTH, VERTICAL), (i::X, VERTICAL), (i::HEIGHT, HORIZONTAL), (i::Y, HORIZONTAL)] {
                if self.solves.get() == turn
                    && let Some((_, v)) = to.iter().find(|(s, _)| *s == slot)
                {
                    let outer = self.crossing.replace(other);
                    o.set(slot, v.clone());
                    self.crossing.set(outer);
                }
            }
        } else {
            o.set_together(&to);
        }
        self.updating.set(self.updating.get() - 1);
    }
}

fn with(o: &Obj, f: impl FnOnce(&AnchorState)) {
    if let Some(s) = item::state(o).anchors.get() {
        f(s);
    }
}

/// Whether an item may be anchored so. Qt asks when an anchor is set, or when the item is complete, and not again.
fn allowed(o: &Obj, slot: Slot, to: &Value) -> bool {
    let target = match to {
        Value::Edge(t, _) if LINES.contains(&slot) => t.upgrade(),
        Value::Object(t) if matches!(slot, anchors::FILL | anchors::CENTER_IN) => Some(t.clone()),
        _ => None,
    };
    let Some(t) = target else { return true };
    let parent = parent_item(o);
    let what = match () {
        () if t == *o && LINES.contains(&slot) => "Cannot anchor item to self.",
        () if parent.as_ref() == Some(&t) || parent_item(&t) == parent => return true,
        () => "Cannot anchor to an item that isn't a parent or sibling.",
    };
    o.warn(what);
    false
}

pub fn complete(o: &Obj) {
    with(o, |s| {
        for slot in LINES.into_iter().chain([anchors::FILL, anchors::CENTER_IN]) {
            if s.used(slot) && !allowed(o, slot, &s.fields.get(slot)) {
                s.fields.set_quiet(slot, if LINES.contains(&slot) { Value::Undefined } else { Value::Null });
            }
        }
        s.ready.set(true);
        s.follow(o);
        s.update(o);
    });
}

pub fn own_geometry_changed(o: &Obj) {
    if o.is_complete() {
        with(o, |s| {
            // What it is doing itself needs no answer, but a text can be higher with the width it is given.
            let Known(width, height) = s.solved_for.get();
            let is_other = |known: f64, slot| !known.is_nan() && known != o.num(slot);
            let other = || is_other(width, i::WIDTH) || is_other(height, i::HEIGHT);
            if s.updating.get() == 0 || other() {
                s.update(o);
            }
        });
    }
}

/// Whether anchors decide the item's place, which positioners and layouts complain about.
pub fn is_anchored(o: &Obj) -> bool {
    o.base_state::<item::ItemState>().and_then(|i| i.anchors.get()).is_some_and(|s| {
        let a = &s.fields;
        LINES.iter().any(|l| matches!(a.get(*l), Value::Edge(..)))
            || a.obj(anchors::FILL).is_some()
            || a.obj(anchors::CENTER_IN).is_some()
    })
}

/// Whether anchors decide the item's place on any of the axes. Those to a baseline don't count.
pub(crate) fn anchored_along(o: &Obj, axes: u8) -> bool {
    use anchors::{BOTTOM, HORIZONTAL_CENTER, LEFT, RIGHT, TOP, VERTICAL_CENTER};
    o.base_state::<item::ItemState>().and_then(|i| i.anchors.get()).is_some_and(|s| {
        let a = &s.fields;
        let line = |l: &Slot| matches!(a.get(*l), Value::Edge(..));
        (axes & HORIZONTAL != 0 && [LEFT, RIGHT, HORIZONTAL_CENTER].iter().any(line))
            || (axes & VERTICAL != 0 && [TOP, BOTTOM, VERTICAL_CENTER].iter().any(line))
            || a.obj(anchors::FILL).is_some()
            || a.obj(anchors::CENTER_IN).is_some()
    })
}

/// AnchorAnimation owns the geometry between the two solved layouts.
pub(crate) fn animating(o: &Obj, on: bool) {
    with(o, |s| {
        if s.animating.replace(on) && !on {
            s.update(o);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_anchor_fields_promote_in_slot_order_after_spilling() {
        let root = crate::fixture::create("import QtQuick\nItem {}");
        let fields = &state(&root).fields;
        let offsets = [
            anchors::BASELINE_OFFSET,
            anchors::TOP_MARGIN,
            anchors::BOTTOM_MARGIN,
            anchors::LEFT_MARGIN,
            anchors::RIGHT_MARGIN,
        ];
        for (n, slot) in offsets.into_iter().enumerate() {
            fields.set_quiet(slot, n as f64 + 1.);
        }
        fields.set_quiet(anchors::TOP_MARGIN, 12.);
        assert_eq!(fields.num(anchors::TOP_MARGIN), 12.);
        assert_eq!(fields.num(anchors::MARGINS), 0.);
        let group = root.group(i::ANCHOR_GROUP).unwrap();
        for (slot, n) in offsets.into_iter().zip([1., 12., 3., 4., 5.]) {
            assert_eq!(group.num(slot), n);
        }
    }

    #[test]
    fn a_cross_axis_resize_does_not_repeat_a_solve() {
        let root = crate::fixture::create(
            "import QtQuick
Item {
                Item { id: target; height: 25 }
                Item { height: 5; anchors.verticalCenter: target.verticalCenter }
            }",
        );
        let children = item::children(&root);
        let [target, label] = children.as_slice() else { panic!() };
        let s = state(label);
        let initial = s.solves.get();
        target.set(i::WIDTH, 50.);
        label.set(i::WIDTH, 10.);
        assert_eq!(s.solves.get(), initial);
        target.set(i::HEIGHT, 31.);
        assert_eq!(label.num(i::Y), 13.);
        assert_eq!(s.solves.get(), initial + 1);
    }

    #[test]
    fn initial_anchors_and_inherited_margins_solve_once_each() {
        let root = crate::fixture::create(
            r#"import QtQuick
            Item {
                width: 100; height: 80
                Item {
                    anchors.fill: parent
                    anchors.leftMargin: 3
                    anchors.margins: 7
                }
            }"#,
        );
        let child = item::children(&root)[0].clone();
        assert!(!child.has_group(i::ANCHOR_GROUP));
        let a = child.group(i::ANCHOR_GROUP).unwrap();
        let s = state(&child);
        assert_eq!(s.solves.get(), 1);
        assert_eq!(item::geometry(&child), Rect::new(3., 7., 90., 66.));
        a.set(anchors::MARGINS, 9.);
        assert_eq!(s.solves.get(), 2);
        assert_eq!(item::geometry(&child), Rect::new(3., 9., 88., 62.));
        item::set_size(&root, 130., 90.);
        assert_eq!(s.solves.get(), 3);
        assert_eq!(item::geometry(&child), Rect::new(3., 9., 118., 72.));
    }

    #[test]
    fn inheriting_the_same_direction_does_not_repeat_anchor_work() {
        let root = crate::fixture::create(
            "import QtQuick\nItem {
            width: 100
            LayoutMirroring.childrenInherit: true
            Item { width: 10; anchors.left: parent.left }
        }",
        );
        let child = item::children(&root).remove(0);
        let s = state(&child);
        assert_eq!(s.solves.get(), 1);
        let m = root.attached_if(&crate::attached::MIRROR).unwrap();
        m.set(crate::attached::mirror::ENABLED, true);
        assert_eq!(child.num(i::X), 90.);
        m.set(crate::attached::mirror::INHERIT, false);
        assert_eq!(child.num(i::X), 0.);
    }

    /// The sizes are Qt's.
    #[test]
    fn a_filled_item_keeps_its_box_against_its_own_bindings() {
        let root = crate::fixture::create(
            "import QtQuick
Item {
            width: 473; height: 266
            Item { anchors.fill: parent; height: width * 0.625 }
            Item { anchors.fill: parent; width: height * 2 }
            Item { anchors.fill: parent; anchors.margins: 8; height: width * 0.625; x: width / 2 }
            Item { anchors.left: parent.left; anchors.right: parent.right; height: width * 2 }
        }",
        );
        let items = item::children(&root);
        let boxes = || items.iter().map(item::geometry).collect::<Vec<_>>();
        let expected = |w: f64, h: f64| {
            let whole = Rect::new(0., 0., w, h);
            vec![whole, whole, Rect::new(8., 8., w - 16., h - 16.), Rect::new(0., 0., w, w * 2.)]
        };
        assert_eq!(boxes(), expected(473., 266.));
        item::set_size(&root, 300., 169.);
        assert_eq!(boxes(), expected(300., 169.));
        root.set(i::HEIGHT, 50.);
        root.set(i::WIDTH, 200.);
        assert_eq!(boxes(), expected(200., 50.));
    }

    #[test]
    fn mirrored_fill_and_center_follow_resizes_and_late_offsets() {
        let root = crate::fixture::create(
            "import QtQuick\nItem {
            width: 31; height: 23
            LayoutMirroring.enabled: true
            LayoutMirroring.childrenInherit: true
            Rectangle { anchors.fill: parent }
            Rectangle { width: 5; height: 3; anchors.centerIn: parent }
        }",
        );
        let items = item::children(&root);
        let (fill, middle) = (&items[0], &items[1]);
        assert_eq!(item::geometry(fill), Rect::new(0., 0., 31., 23.));
        assert_eq!(item::geometry(middle), Rect::new(13., 10., 5., 3.));
        item::set_size(&root, 40., 30.);
        assert_eq!(item::geometry(fill), Rect::new(0., 0., 40., 30.));
        assert_eq!(item::geometry(middle), Rect::new(17., 13., 5., 3.));
        fill.group(i::ANCHOR_GROUP).unwrap().set(anchors::RIGHT_MARGIN, 3.);
        middle.group(i::ANCHOR_GROUP).unwrap().set(anchors::HORIZONTAL_CENTER_OFFSET, 4.);
        assert_eq!(item::geometry(fill), Rect::new(3., 0., 37., 30.));
        assert_eq!(item::geometry(middle), Rect::new(13., 13., 5., 3.));
    }
}
