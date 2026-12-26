//! `PathView`: rows go round along a path. `offset` says how many rows the first has gone.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use dux_engine::builtin::{self, QT_OBJECT};
use dux_engine::model::Change;
use dux_engine::models::delegates::{Delegates, Event, Instances, Listener, moved};
use dux_engine::types::{PropInfo, PropTy};
use dux_engine::{Atom, Def, Engine, Mode, Native, Obj, Slot, Ty, Type, Value, WeakObj, class, flag, qt_api};
use dux_scene::Point;

use crate::clock::{self, Subscription};
use crate::easing::{Easing, Type as Curve};
use crate::item::{self, ITEM, Visual, is_item, set_parent_item};
use crate::path;
use crate::pointer::{Phase, Pointer};
use crate::scene::{self, Input};
use crate::{focus, polish};

/// The velocity is the mean of this many moves.
const SAMPLES: usize = 3;
/// A pointer that rested so long before its release doesn't flick.
const REST_MS: f64 = 50.0;
const MINIMUM_VELOCITY: f64 = 75.0;

class! {
    pub PATH_VIEW "PathView": ITEM, mod path_view {
        state: |o| Rc::new(State::new(o));
        attached: PATH_ATTACHED;
        props {
            MODEL "model": Ty::Var;
            PATH_SLOT "path": Ty::Object("Path");
            CURRENT_INDEX "currentIndex": Ty::Int;
            CURRENT_ITEM "currentItem": Ty::Object("Item"), flag::READONLY;
            OFFSET "offset": Ty::Real;
            HIGHLIGHT "highlight": Ty::Component;
            HIGHLIGHT_ITEM "highlightItem": Ty::Object("Item"), flag::READONLY;
            RANGE_BEGIN "preferredHighlightBegin": Ty::Real;
            RANGE_END "preferredHighlightEnd": Ty::Real;
            RANGE "highlightRangeMode": Ty::Enum("HighlightRangeMode") => Def::Num(2.0);
            MOVE_DURATION "highlightMoveDuration": Ty::Int => Def::Num(300.0);
            DRAG_MARGIN "dragMargin": Ty::Real;
            MAXIMUM_FLICK_VELOCITY "maximumFlickVelocity": Ty::Real => Def::Num(2500.0);
            FLICK_DECELERATION "flickDeceleration": Ty::Real => Def::Num(100.0);
            INTERACTIVE "interactive": Ty::Bool => Def::Bool(true);
            MOVING "moving": Ty::Bool, flag::READONLY;
            FLICKING "flicking": Ty::Bool, flag::READONLY;
            DRAGGING "dragging": Ty::Bool, flag::READONLY;
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            DELEGATE "delegate": Ty::Component;
            ON_PATH "pathItemCount": Ty::Int, flag::RESET => Def::Num(-1.0);
            SNAP "snapMode": Ty::Enum("SnapMode");
            DIRECTION "movementDirection": Ty::Enum("MovementDirection");
            CACHE "cacheItemCount": Ty::Int;
        }
        signals {
            MOVEMENT_STARTED "movementStarted";
            MOVEMENT_ENDED "movementEnded";
            FLICK_STARTED "flickStarted";
            FLICK_ENDED "flickEnded";
            DRAG_STARTED "dragStarted";
            DRAG_ENDED "dragEnded";
            // Qt declares it and never gives it.
            SNAP_POSITION_CHANGED "snapPositionChanged";
        }
        methods {
            "incrementCurrentIndex()" => |o, _| {
                o.set(path_view::CURRENT_INDEX, o.num(path_view::CURRENT_INDEX) + 1.0);
                Ok(Value::Undefined)
            };
            "decrementCurrentIndex()" => |o, _| {
                o.set(path_view::CURRENT_INDEX, o.num(path_view::CURRENT_INDEX) - 1.0);
                Ok(Value::Undefined)
            };
            "positionViewAtIndex(int,int)" => |o, a| {
                if a.len() < 2 {
                    return Err(dux_engine::Error::new("Insufficient arguments"));
                }
                let n = |i: usize| a.get(i).map_or(f64::NAN, Value::number);
                let count = state(o).count() as f64;
                if count > 0.0 && n(0).is_finite() {
                    // One past the end counts from the start again.
                    state(o).position_view(o, n(0).trunc().rem_euclid(count), n(1));
                }
                Ok(Value::Undefined)
            };
            "indexAt(double,double)" => |o, a| {
                Ok(state(o).row_at(a).and_then(|s| s.index.get()).map_or(Value::Number(-1.0), Value::from))
            };
            "itemAt(double,double)" => |o, a| Ok(Value::object(state(o).row_at(a).map(|s| s.item.clone())));
            "itemAtIndex(int)" => |o, a| {
                let n = a.first().map_or(f64::NAN, Value::number);
                Ok(Value::object(if n >= 0.0 { state(o).row(n as usize).map(|s| s.item.clone()) } else { None }))
            };
        }
        enums {
            "HighlightRangeMode" { NoHighlightRange = 0, ApplyRange = 1, StrictlyEnforceRange = 2 }
            "SnapMode" { NoSnap = 0, SnapToItem = 1, SnapOneItem = 2 }
            "MovementDirection" { Shortest = 0, Negative = 1, Positive = 2 }
            "PositionMode" { Beginning = 0, Center = 1, End = 2, Contain = 4, SnapPosition = 5 }
        }
    }
}

class! {
    /// What `PathView.` reaches on an item. Its type has the path's attributes as well.
    pub PATH_ATTACHED "QQuickPathViewAttached": QT_OBJECT, mod attached {
        kind: Kind::Abstract("");
        props {
            VIEW "view": Ty::Object("Item"), flag::READONLY | flag::FINAL;
            IS_CURRENT "isCurrentItem": Ty::Bool, flag::READONLY | flag::FINAL;
            IS_ON_PATH "onPath": Ty::Bool, flag::READONLY | flag::FINAL;
        }
        notify {
            "currentItemChanged" => "isCurrentItem";
            "pathChanged" => "onPath";
        }
    }
}

struct Shown {
    item: Obj,
    index: Cell<Option<usize>>,
}

/// How the offset moves without a pointer.
#[derive(Clone, Copy)]
enum Way {
    /// To a row, in the time of the highlight's moves.
    Eased { from: f64, by: f64, ms: f64 },
    /// After a drag, ever slower.
    Glide { from: f64, velocity: f64, by: f64 },
}

struct Motion {
    way: Way,
    began: Instant,
    _frames: Subscription,
}

struct Press {
    id: u64,
    at: Point,
    along: f64,
    drags: bool,
    last_ms: u64,
    /// In pixels a second along the path.
    samples: Vec<f64>,
}

struct State {
    own: Delegates,
    source: RefCell<Rc<dyn Instances>>,
    listener: Listener,
    items: RefCell<Vec<Rc<Shown>>>,
    /// Held apart from `items`: it stays when it leaves the path.
    current: RefCell<Option<Obj>>,
    count: Cell<usize>,
    dirty: Cell<bool>,
    filling: Cell<bool>,
    /// The type of the items' attached objects.
    names: RefCell<Option<Rc<Type>>>,
    /// The path that is listened to.
    watched: RefCell<Option<(WeakObj, u64)>>,
    motion: RefCell<Option<Motion>>,
    press: RefCell<Option<Press>>,
    /// From where to where the highlight goes, as parts of the path.
    highlight: Cell<[f64; 2]>,
    glides: RefCell<Option<(Instant, Subscription)>>,
}

fn state(o: &Obj) -> &State {
    o.state().expect("a PathView has its state")
}

struct Part;

impl Visual for Part {
    fn polish(&self, o: &Obj) {
        if state(o).dirty.get() {
            state(o).layout(o);
        }
    }
}

fn whole(offset: f64, count: usize) -> f64 {
    let to = offset.rem_euclid(count as f64);
    // The rest of a tiny negative number is the divisor itself.
    if to >= count as f64 { 0.0 } else { to }
}

impl State {
    fn new(o: &Obj) -> Self {
        let me = o.downgrade();
        let listener: Listener = Rc::new(move |e| {
            if let Some(o) = me.upgrade() {
                state(&o).heard(&o, e);
            }
        });
        let own = Delegates::with_retirement(o, crate::scene::retire_row);
        own.watch(&listener);
        Self {
            source: RefCell::new(Rc::new(own.clone())),
            own,
            listener,
            items: RefCell::default(),
            current: RefCell::default(),
            count: Cell::default(),
            dirty: Cell::default(),
            filling: Cell::default(),
            names: RefCell::default(),
            watched: RefCell::default(),
            motion: RefCell::default(),
            press: RefCell::default(),
            highlight: Cell::default(),
            glides: RefCell::default(),
        }
    }

    fn source(&self) -> Rc<dyn Instances> {
        self.source.borrow().clone()
    }

    fn count(&self) -> usize {
        self.source().count()
    }

    fn shown(&self) -> Vec<Rc<Shown>> {
        self.items.borrow().clone()
    }

    fn row(&self, index: usize) -> Option<Rc<Shown>> {
        self.items.borrow().iter().find(|s| s.index.get() == Some(index)).cloned()
    }

    fn row_at(&self, a: &[Value]) -> Option<Rc<Shown>> {
        let n = |i: usize| a.get(i).map_or(f64::NAN, Value::number);
        self.at(Point::new(n(0), n(1)))
    }

    fn at(&self, p: Point) -> Option<Rc<Shown>> {
        self.shown().into_iter().find(|s| {
            let g = item::geometry(&s.item);
            p.x >= g.x && p.x < g.x + g.w && p.y >= g.y && p.y < g.y + g.h
        })
    }

    // Measures

    /// How many rows the path holds.
    fn slots(&self, o: &Obj) -> f64 {
        let (count, wanted) = (self.count() as f64, o.num(path_view::ON_PATH));
        if wanted > 0.0 && wanted < count { wanted } else { count }
    }

    fn range(&self, o: &Obj) -> Option<(f64, f64)> {
        let (begin, end) = (o.num(path_view::RANGE_BEGIN), o.num(path_view::RANGE_END));
        (o.num(path_view::RANGE) != 0.0 && begin <= end).then_some((begin, end))
    }

    fn is_strict(&self, o: &Obj) -> bool {
        o.num(path_view::RANGE) == 2.0 && self.range(o).is_some()
    }

    /// Where a row is, as a part of the path. Rows from 1 on aren't on it.
    fn place(&self, o: &Obj, index: usize) -> f64 {
        let count = self.count().max(1) as f64;
        let mapped = count / self.slots(o).max(1.0);
        let start = self.range(o).map_or(0.0, |r| r.0);
        let at = (index as f64 + o.num(path_view::OFFSET)).rem_euclid(count) / count;
        (at + start / mapped).rem_euclid(1.0) * mapped
    }

    /// Whether a row off the path keeps its item.
    fn is_cached(&self, o: &Obj, place: f64) -> bool {
        let slots = self.slots(o).max(1.0);
        // Half of them on each side.
        let (cache, mapped) = (o.num(path_view::CACHE) / 2.0 / slots, self.count() as f64 / slots);
        cache > 0.0 && (place < 1.0 + cache || place > mapped - cache)
    }

    // Items

    fn path(&self, o: &Obj) -> Option<Obj> {
        o.obj(path_view::PATH_SLOT)
    }

    /// The type of the items' attached objects.
    fn names(&self, o: &Obj, path: &Obj) -> Rc<Type> {
        if let Some(t) = &*self.names.borrow() {
            return t.clone();
        }
        // Inside another view's item it is that view's type.
        let now = o.engine().native_type(&PATH_ATTACHED);
        let base = if now.props.len() == PATH_ATTACHED.slot_count() { now } else { now.base.clone().unwrap_or(now) };
        let mut t = Type::derived(base.name, Some(base.clone()), &PATH_ATTACHED);
        for name in path::attributes(path) {
            let name = Atom::new(&name);
            if t.member(name).is_none() {
                t.add_prop(PropInfo { name, ty: PropTy::Native(Ty::Var), default: &Def::Zero, flags: flag::READONLY });
            }
        }
        let t = Rc::new(t);
        *self.names.borrow_mut() = Some(t.clone());
        t
    }

    /// Runs `f`, in which attached objects get the attributes of this view's path.
    fn with_names<T>(&self, o: &Obj, f: impl FnOnce() -> T) -> T {
        let Some(p) = self.path(o) else { return f() };
        let old = o.engine().swap_native_type(&PATH_ATTACHED, Some(self.names(o, &p)));
        let made = f();
        o.engine().swap_native_type(&PATH_ATTACHED, old);
        made
    }

    fn attached(&self, o: &Obj, item: &Obj) -> Obj {
        match item.attached_if(&PATH_ATTACHED) {
            Some(a) => a,
            None => self.with_names(o, || item.attached(&PATH_ATTACHED)),
        }
    }

    fn put_attributes(&self, o: &Obj, item: &Obj, at: f64) {
        let Some(p) = self.path(o) else { return };
        let a = self.attached(o, item);
        let at = at.clamp(0.0, 1.0);
        let extra = a.ty().props.iter().enumerate().skip(PATH_ATTACHED.slot_count());
        let all: Vec<_> = extra.map(|(i, x)| (i, Value::Number(path::attribute(&p, x.name.str(), at)))).collect();
        a.set_together(&all);
    }

    /// Puts an item on the path, with the attributes of the place.
    fn put(&self, o: &Obj, item: &Obj, at: f64) {
        self.put_attributes(o, item, at);
        let Some(p) = self.path(o) else { return };
        let at = at.clamp(0.0, 1.0);
        let to = path::point_at(&p, at);
        let g = item::geometry(item);
        item::set_position(item, Point::new(to.x - g.w / 2.0, to.y - g.h / 2.0));
    }

    fn heard(&self, o: &Obj, e: &Event<'_>) {
        match e {
            Event::Rows(all) if o.is_complete() => self.rows_changed(o, all),
            Event::Init(index, i) if is_item(i) => {
                if i.parent().is_none() {
                    i.set_parent(Some(o));
                }
                set_parent_item(i, Some(o));
                i.set(item::item::Z, *index as f64 + 1.0);
                let a = self.attached(o, i);
                a.set(attached::VIEW, o.clone());
                let at = self.place(o, *index);
                if at < 1.0 {
                    a.set(attached::IS_ON_PATH, true);
                    self.put_attributes(o, i, at);
                }
            }
            _ => {}
        }
    }

    fn make(&self, o: &Obj, index: usize) -> Option<Obj> {
        let i = self.with_names(o, || self.source().object(index, Mode::Now))?;
        if !is_item(&i) {
            o.obj(path_view::DELEGATE).as_ref().unwrap_or(o).warn("Delegate must be of Item type");
            self.source().release(&i, false);
            return None;
        }
        // An item that existed before the view.
        if item::parent_item(&i).as_ref() != Some(o) {
            self.heard(o, &Event::Init(index, &i));
        }
        Some(i)
    }

    fn drop_item(&self, o: &Obj, s: &Shown) {
        if !s.item.is_destroyed() {
            self.attached(o, &s.item).set(attached::IS_ON_PATH, false);
        }
        self.source().release(&s.item, false);
    }

    fn clear(&self, o: &Obj) {
        let current = self.current.take();
        if let Some(c) = current {
            self.source().release(&c, false);
            o.set_quiet(path_view::CURRENT_ITEM, Value::Null);
        }
        for s in self.items.take() {
            self.source().release(&s.item, false);
        }
    }

    /// Items for the rows on the path, and none for the others.
    fn refill(&self, o: &Obj) {
        let count = self.count();
        if !o.is_complete() || self.path(o).is_none() || self.filling.replace(true) {
            return;
        }
        let mut kept = Vec::new();
        for s in self.items.take() {
            let at = s.index.get().map(|i| self.place(o, i));
            match at {
                Some(at) if at < 1.0 || self.is_cached(o, at) => {
                    self.attached(o, &s.item).set(attached::IS_ON_PATH, at < 1.0);
                    self.put(o, &s.item, at);
                    kept.push(s);
                }
                _ => self.drop_item(o, &s),
            }
        }
        *self.items.borrow_mut() = kept;
        for (i, back) in self.order(o, count) {
            if self.row(i).is_some() {
                continue;
            }
            let Some(item) = self.make(o, i) else { break };
            let at = self.place(o, i);
            // The current item can come back.
            self.attached(o, &item).set(attached::IS_ON_PATH, at < 1.0);
            self.put(o, &item, at);
            let made = Rc::new(Shown { item, index: Cell::new(Some(i)) });
            let mut items = self.items.borrow_mut();
            if back { items.insert(0, made) } else { items.push(made) }
        }
        self.filling.set(false);
        self.put_highlight(o);
    }

    /// The rows that need items, from the one the view is about, and whether they are before it.
    fn order(&self, o: &Obj, count: usize) -> Vec<(usize, bool)> {
        if count == 0 {
            return Vec::new();
        }
        let first = if self.range(o).is_some() {
            o.num(path_view::CURRENT_INDEX).rem_euclid(count as f64) as usize
        } else {
            (count as f64 - o.num(path_view::OFFSET)).ceil().rem_euclid(count as f64) as usize
        };
        let all: Vec<f64> = (0..count).map(|i| self.place(o, i)).collect();
        let wanted = |i: usize| all[i] < 1.0 || self.is_cached(o, all[i]);
        let forward = (0..count).map(|n| (first + n) % count);
        let mut found = Vec::new();
        let mut last = -1.0;
        for i in forward {
            if !wanted(i) || all[i] < last {
                break;
            }
            last = all[i];
            found.push(i);
        }
        let back = (1..count).map(|n| (first + count - n) % count).filter(|i| wanted(*i));
        let back: Vec<usize> = back.filter(|i| !found.contains(i)).collect();
        let mut found: Vec<_> = found.into_iter().map(|i| (i, false)).collect();
        found.extend(back.into_iter().map(|i| (i, true)));
        found
    }

    fn relayout(&self, o: &Obj) {
        if o.is_complete() {
            self.dirty.set(true);
            polish::request(o);
        }
    }

    fn layout(&self, o: &Obj) {
        self.dirty.set(false);
        // Rows may have moved.
        let place = |s: &Shown| s.index.get().map_or(f64::MAX, |i| self.place(o, i));
        self.items.borrow_mut().sort_by(|a, b| place(a).total_cmp(&place(b)));
        self.refill(o);
        self.take_current(o);
    }

    fn regenerate(&self, o: &Obj) {
        if o.is_complete() {
            self.clear(o);
            self.refill(o);
            self.take_current(o);
        }
    }

    // The current row

    fn take_current(&self, o: &Obj) {
        if self.swap_current(o) {
            o.announce(path_view::CURRENT_ITEM);
        }
    }

    /// Says that the current index is another one, between the items' part and the view's.
    fn tell_index(&self, o: &Obj) {
        let swapped = self.swap_current(o);
        o.announce(path_view::CURRENT_INDEX);
        if swapped {
            o.announce(path_view::CURRENT_ITEM);
        }
    }

    /// Has the item of the current index as the current one. Whether that is another one.
    fn swap_current(&self, o: &Obj) -> bool {
        let count = self.count();
        let index = o.num(path_view::CURRENT_INDEX);
        let old = self.current.borrow().clone();
        let new = if count > 0 && index >= 0.0 && index < count as f64 && self.path(o).is_some() {
            self.make(o, index as usize)
        } else {
            None
        };
        if old == new {
            if let Some(c) = &new {
                self.source().release(c, false);
            }
            return false;
        }
        *self.current.borrow_mut() = new.clone();
        if let Some(c) = &old {
            if !c.is_destroyed() {
                self.attached(o, c).set(attached::IS_CURRENT, false);
            }
            self.source().release(c, false);
        }
        if let Some(c) = &new {
            c.set(item::item::FOCUS, true);
            self.attached(o, c).set(attached::IS_CURRENT, true);
        }
        o.set_quiet(path_view::CURRENT_ITEM, Value::object(new));
        true
    }

    /// Without rows the index is 0.
    fn first_of_none(&self, o: &Obj) {
        if o.num(path_view::CURRENT_INDEX) != 0.0 {
            o.set_quiet(path_view::CURRENT_INDEX, 0.0);
            o.announce(path_view::CURRENT_INDEX)
        }
    }

    fn choose(&self, o: &Obj, index: f64) {
        let count = self.count();
        if count == 0 {
            self.first_of_none(o);
            return;
        }
        let index = index.rem_euclid(count as f64);
        if index == o.num(path_view::CURRENT_INDEX) {
            return;
        }
        o.set_quiet(path_view::CURRENT_INDEX, index);
        self.go_to(o, index, o.num(path_view::MOVE_DURATION));
        self.tell_index(o);
    }

    /// Brings a row to where the range wants it.
    fn go_to(&self, o: &Obj, index: f64, ms: f64) {
        let count = self.count() as f64;
        let home = count - index;
        let to = match self.range(o) {
            Some(_) if self.is_strict(o) => Some(home),
            Some((begin, end)) => {
                let at = self.place(o, index as usize);
                if at < begin {
                    Some(home)
                } else if at > end {
                    Some(home + (end - begin) * self.slots(o))
                } else {
                    None
                }
            }
            None => None,
        };
        if let Some(to) = to {
            self.move_to(o, to, ms);
        }
        self.send_highlight(o, ms);
    }

    // Moving

    fn set_offset(&self, o: &Obj, to: f64, follows: bool) {
        let count = self.count();
        let to = if count > 0 && o.is_complete() { whole(to, count) } else { to };
        if to == o.num(path_view::OFFSET) {
            return;
        }
        o.set_quiet(path_view::OFFSET, to);
        if self.glides.borrow().is_none() {
            self.highlight.set([self.highlight_place(o); 2]);
        }
        self.refill(o);
        o.announce(path_view::OFFSET);
        if follows && self.is_strict(o) && count > 0 {
            let index = (count as f64 - to).round().rem_euclid(count as f64);
            if index != o.num(path_view::CURRENT_INDEX) {
                o.set_quiet(path_view::CURRENT_INDEX, index);
                self.tell_index(o);
            }
        }
    }

    /// The way round that `movementDirection` allows.
    fn way_to(&self, o: &Obj, to: f64) -> f64 {
        let count = self.count() as f64;
        let by = (to - o.num(path_view::OFFSET)).rem_euclid(count);
        match o.num(path_view::DIRECTION) as u32 {
            1 => by,
            2 if by > 0.0 => by - count,
            0 if by > count / 2.0 => by - count,
            _ => by,
        }
    }

    fn move_to(&self, o: &Obj, to: f64, ms: f64) {
        self.motion.take();
        let by = self.way_to(o, to);
        if ms <= 0.0 || by == 0.0 {
            self.set_offset(o, to, false);
            return;
        }
        self.start(o, Way::Eased { from: o.num(path_view::OFFSET), by, ms });
    }

    fn start(&self, o: &Obj, way: Way) {
        let me = o.downgrade();
        let frames = clock::subscribe(o.engine(), move |now| {
            if let Some(o) = me.upgrade().filter(|o| !o.is_ending()) {
                state(&o).advance(&o, now);
            }
        });
        *self.motion.borrow_mut() = Some(Motion { way, began: clock::now(o.engine()), _frames: frames });
    }

    fn advance(&self, o: &Obj, now: Instant) {
        let Some((way, began)) = self.motion.borrow().as_ref().map(|m| (m.way, m.began)) else { return };
        let ms = now.saturating_duration_since(began).as_secs_f64() * 1000.0;
        let (to, done) = match way {
            Way::Eased { from, by, ms: all } => {
                let t = (ms / all).min(1.0);
                (from + by * Easing { kind: Curve::InOutQuad, ..Default::default() }.value(t), t == 1.0)
            }
            Way::Glide { from, velocity, by } => {
                let accel = velocity * velocity / (2.0 * by.abs());
                let (t, all) = (ms / 1000.0, velocity.abs() / accel);
                if t >= all {
                    (from + by, true)
                } else {
                    (from + velocity * t - velocity.signum() * accel * t * t / 2.0, false)
                }
            }
        };
        if done {
            self.motion.take();
        }
        self.set_offset(o, to, matches!(way, Way::Glide { .. }));
        if done && self.press.borrow().is_none() {
            self.rest(o);
        }
    }

    fn set_moving(&self, o: &Obj, on: bool) {
        if o.flag(path_view::MOVING) != on {
            o.set(path_view::MOVING, on);
            o.emit(if on { path_view::MOVEMENT_STARTED } else { path_view::MOVEMENT_ENDED }, &[]);
        }
    }

    fn rest(&self, o: &Obj) {
        if o.flag(path_view::FLICKING) {
            o.set(path_view::FLICKING, false);
            o.emit(path_view::FLICK_ENDED, &[]);
        }
        self.set_moving(o, false);
    }

    fn stop(&self, o: &Obj) {
        self.motion.take();
        self.rest(o);
    }

    fn snaps(&self, o: &Obj) -> bool {
        self.is_strict(o) || o.num(path_view::SNAP) != 0.0
    }

    /// Without momentum: to the nearest row, where rows have fixed places.
    fn come_to_rest(&self, o: &Obj) {
        let to = o.num(path_view::OFFSET).round();
        if self.snaps(o) && to != o.num(path_view::OFFSET) {
            self.motion.take();
            let by = to - o.num(path_view::OFFSET);
            self.start(
                o,
                Way::Eased { from: o.num(path_view::OFFSET), by, ms: o.num(path_view::MOVE_DURATION).max(1.0) },
            );
        } else {
            self.rest(o);
        }
    }

    /// `velocity` in pixels a second.
    fn flick(&self, o: &Obj, velocity: f64) {
        let Some(p) = self.path(o) else { return };
        let most = o.num(path_view::MAXIMUM_FLICK_VELOCITY).abs().min(f64::INFINITY);
        let velocity = velocity.clamp(-most, most) / path::length(&p).max(1.0) * self.slots(o);
        let accel = o.num(path_view::FLICK_DECELERATION).max(0.001) / 10.0;
        let (from, last) = (o.num(path_view::OFFSET), self.count() as f64 - 1.0);
        let far = velocity * velocity / (2.0 * accel);
        let by = if !self.snaps(o) {
            far.min(last) * velocity.signum()
        } else if o.num(path_view::SNAP) == 2.0 {
            // To the next row, not beyond one it is at but for rounding.
            let to = if velocity > 0.0 { (from - 1e-3).floor() + 1.0 } else { (from + 1e-3).ceil() - 1.0 };
            to - from
        } else {
            (from + (far + 0.25).round().min(last) * velocity.signum()).round() - from
        };
        if by * velocity <= 0.0 {
            return self.come_to_rest(o);
        }
        o.set(path_view::FLICKING, true);
        o.emit(path_view::FLICK_STARTED, &[]);
        self.start(o, Way::Glide { from, velocity, by });
    }

    fn position_view(&self, o: &Obj, index: f64, mode: f64) {
        let count = self.count() as f64;
        let slots = self.slots(o);
        let home = count - index;
        // With a range these are whole rows from the one it starts in.
        let (begin, center, end) = match self.range(o) {
            Some((at, _)) => {
                let begin = home - (at * slots).floor();
                (begin, begin + (slots / 2.0).floor(), begin + slots - 1.0)
            }
            // The end is just not on the path.
            None => (home, home + (slots - 1e-12) / 2.0, home + slots - 1e-12),
        };
        let to = match mode as i64 {
            0 => begin,
            1 => center,
            2 => end,
            4 if slots == count => return,
            4 if self.range(o).is_some() => {
                let offset = o.num(path_view::OFFSET);
                if (begin..=end).contains(&offset) {
                    return;
                }
                let past = (offset - begin).rem_euclid(count);
                if past - (slots - 1.0) <= count - past { end } else { begin }
            }
            4 => {
                let (at, mapped) = (self.place(o, index as usize), count / slots);
                if at < 1.0 {
                    return;
                }
                if at - 1.0 < mapped - at { end } else { begin }
            }
            5 => home,
            _ => return,
        };
        self.stop(o);
        // A strict range has a row in it.
        let to = if self.is_strict(o) { (to + 1e-9).round() } else { to };
        if to != o.num(path_view::OFFSET) && whole(to, count as usize) == o.num(path_view::OFFSET) {
            // A round more is told as a change.
            o.announce(path_view::OFFSET);
        }
        self.set_offset(o, to, true);
    }

    // The highlight

    fn make_highlight(&self, o: &Obj) {
        let old = o.obj(path_view::HIGHLIGHT_ITEM);
        let made = match o.obj(path_view::HIGHLIGHT) {
            Some(c) => match builtin::make(&c, None, |i| {
                i.set_parent(Some(o));
                if is_item(i) {
                    set_parent_item(i, Some(o));
                }
            }) {
                Ok(i) => Some(i),
                Err(e) => {
                    o.engine().warn(&e);
                    None
                }
            },
            None => {
                let i = Obj::of(o.engine(), &ITEM);
                i.set_parent(Some(o));
                set_parent_item(&i, Some(o));
                Some(i)
            }
        };
        o.set(path_view::HIGHLIGHT_ITEM, Value::object(made));
        if let Some(i) = old {
            set_parent_item(&i, None);
            i.retire();
        }
        self.put_highlight(o);
    }

    /// Where the highlight belongs.
    fn highlight_place(&self, o: &Obj) -> f64 {
        let count = self.count();
        match self.range(o) {
            Some((begin, _)) if self.is_strict(o) => begin,
            _ if count == 0 => 0.0,
            _ => self.place(o, o.num(path_view::CURRENT_INDEX).rem_euclid(count as f64) as usize).min(1.0),
        }
    }

    fn send_highlight(&self, o: &Obj, ms: f64) {
        let [_, now] = self.highlight.get();
        let to = self.highlight_place(o);
        self.glides.take();
        if ms <= 0.0 || self.is_strict(o) || self.motion.borrow().is_some() || to == now {
            self.put_highlight(o);
            return;
        }
        let me = o.downgrade();
        let frames = clock::subscribe(o.engine(), move |now| {
            if let Some(o) = me.upgrade().filter(|o| !o.is_ending()) {
                state(&o).glide_highlight(&o, now);
            }
        });
        self.highlight.set([now; 2]);
        *self.glides.borrow_mut() = Some((clock::now(o.engine()), frames));
    }

    fn glide_highlight(&self, o: &Obj, now: Instant) {
        let Some(began) = self.glides.borrow().as_ref().map(|g| g.0) else { return };
        let all = o.num(path_view::MOVE_DURATION).max(1.0);
        let t = (now.saturating_duration_since(began).as_secs_f64() * 1000.0 / all).min(1.0);
        let ([from, _], to) = (self.highlight.get(), self.highlight_place(o));
        let mut by = to - from;
        if by.abs() > 0.5 && self.slots(o) == self.count() as f64 {
            by -= by.signum();
        }
        let eased = Easing { kind: Curve::InOutQuad, ..Default::default() }.value(t);
        self.highlight.set([from, if t == 1.0 { to } else { (from + by * eased).rem_euclid(1.0) }]);
        if t == 1.0 {
            self.glides.take();
        }
        self.put_highlight(o);
    }

    fn put_highlight(&self, o: &Obj) {
        if self.glides.borrow().is_none() {
            self.highlight.set([self.highlight_place(o); 2]);
        }
        if self.count() > 0
            && let Some(h) = o.obj(path_view::HIGHLIGHT_ITEM)
        {
            self.put(o, &h, self.highlight.get()[1]);
        }
    }

    // The model

    fn rows_changed(&self, o: &Obj, all: &[Change]) {
        let old = self.count.get();
        let (mut count, mut index) = (old, o.num(path_view::CURRENT_INDEX).max(0.0) as usize);
        let from = o.num(path_view::OFFSET);
        let mut offset = from;
        let (mut touched, mut lost, mut any) = (false, false, false);
        for c in all {
            for s in self.items.borrow().iter() {
                s.index.set(s.index.get().and_then(|i| moved(i, c)));
            }
            any |= !matches!(c, Change::Data { .. });
            let removed = |at: usize, n: usize, offset: &mut f64| {
                if at > index {
                    *offset -= n as f64;
                }
            };
            match *c {
                Change::Insert { at, count: n } => {
                    if count > 0 && at <= index {
                        index += n;
                        touched = true;
                    } else if count > 0 {
                        offset += n as f64;
                    }
                    count += n;
                }
                Change::Remove { at, count: n } => {
                    removed(at, n, &mut offset);
                    count -= n.min(count);
                    if index >= at + n {
                        index -= n;
                        touched = true;
                    } else if index >= at {
                        index = at.min(count.saturating_sub(1));
                        (touched, lost) = (true, true);
                    }
                }
                Change::Move { from, to, count: n } => {
                    let new = moved(index, c).unwrap_or(index);
                    removed(from, n, &mut offset);
                    if to > new {
                        offset += n as f64;
                    }
                    touched |= new != index;
                    index = new;
                }
                Change::Reset => (lost, touched) = (true, true),
                Change::Data { .. } => {}
            }
        }
        if !any {
            return;
        }
        self.motion.take();
        let count = self.count();
        self.count.set(count);
        let mut turned = true;
        if count == 0 {
            self.clear(o);
            (index, offset, touched) = (0, 0.0, true);
        } else {
            turned = self.is_strict(o) || offset != from;
            offset =
                if self.is_strict(o) { (count - index % count) as f64 % count as f64 } else { whole(offset, count) };
        }
        if lost && let Some(c) = self.current.take() {
            self.source().release(&c, false);
            o.set_quiet(path_view::CURRENT_ITEM, Value::Null);
        }
        o.set_quiet(path_view::OFFSET, offset);
        o.set_quiet(path_view::CURRENT_INDEX, index as f64);
        self.relayout(o);
        if turned {
            o.announce(path_view::OFFSET);
        }
        if touched {
            o.announce(path_view::CURRENT_INDEX);
        }
        if count != old {
            o.announce(path_view::COUNT);
        }
        self.rest(o);
    }

    fn take_model(&self, o: &Obj) {
        let v = o.get(path_view::MODEL);
        let shared = v.as_object().and_then(|m| m.as_instances());
        self.own.set_model(if shared.is_some() { &Value::Null } else { &v });
        *self.source.borrow_mut() = match shared {
            Some(s) => {
                s.watch(&self.listener);
                if let Some(d) = s.delegate() {
                    o.set_quiet(path_view::DELEGATE, d);
                }
                s
            }
            None => Rc::new(self.own.clone()),
        };
    }

    /// The offset for the current index, once there are other rows.
    fn start_over(&self, o: &Obj) {
        let count = self.count();
        if count > 0 {
            let index = o.num(path_view::CURRENT_INDEX).rem_euclid(count as f64);
            o.set_quiet(path_view::CURRENT_INDEX, index);
            if self.is_strict(o) {
                o.set_quiet(path_view::OFFSET, (count as f64 - index) % count as f64);
            }
        } else if o.is_complete() {
            self.first_of_none(o)
        }
        self.refill(o);
        self.take_current(o);
        if self.count.replace(count) != count {
            o.announce(path_view::COUNT);
        }
    }

    fn watch_path(&self, o: &Obj) {
        let old = self.watched.take();
        if let Some((p, id)) = old {
            p.disconnect(id);
        }
        let me = o.downgrade();
        *self.watched.borrow_mut() = self.path(o).map(|p| {
            let id = p.on(path::path::CHANGED, move |_, _| {
                if let Some(o) = me.upgrade() {
                    state(&o).refill(&o);
                }
            });
            (p.downgrade(), id)
        });
    }

    // The pointer

    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        let button = if e.is_touch() { 1 } else { e.button };
        let Some(p) = self.path(o).filter(|_| o.flag(path_view::INTERACTIVE) && button == 1) else { return false };
        if self.items.borrow().is_empty() {
            return false;
        }
        let at = e.at(o);
        if !item::contains(o, at) {
            return false;
        }
        let (near, along) = path::nearest(&p, at);
        if self.at(at).is_none() && (near.x - at.x).hypot(near.y - at.y) > o.num(path_view::DRAG_MARGIN) {
            return false;
        }
        // A press holds what moves, and drags at once.
        let drags = o.flag(path_view::MOVING) && self.motion.take().is_some();
        *self.press.borrow_mut() =
            Some(Press { id: e.id, at: near, along, drags, last_ms: e.time_ms, samples: vec![] });
        if o.flag(path_view::FLICKING) {
            o.set(path_view::FLICKING, false);
            o.emit(path_view::FLICK_ENDED, &[]);
        }
        true
    }

    fn drag(&self, o: &Obj, e: &Pointer) {
        let Some(path) = self.path(o) else { return };
        let (near, along) = path::nearest(&path, e.at(o));
        let by = {
            let mut press = self.press.borrow_mut();
            let Some(p) = press.as_mut().filter(|p| p.id == e.id) else { return };
            if !p.drags {
                let limit = qt_api::drag_distance(o.engine());
                if (near.x - p.at.x).abs() > limit || (near.y - p.at.y).abs() > limit {
                    (p.drags, p.at, p.along, p.last_ms) = (true, near, along, e.time_ms);
                    scene::set_keeps_grab(o, true);
                }
                return;
            }
            let mut by = along - std::mem::replace(&mut p.along, along);
            // Across the ends of a closed path.
            if by.abs() > 0.5 {
                by -= by.signum();
            }
            let ms = e.time_ms.saturating_sub(std::mem::replace(&mut p.last_ms, e.time_ms));
            if by == 0.0 {
                return;
            }
            if ms > 0 {
                if p.samples.len() == SAMPLES {
                    p.samples.remove(0);
                }
                p.samples.push(by * path::length(&path) * 1000.0 / ms as f64);
            }
            by
        };
        self.motion.take();
        self.set_offset(o, o.num(path_view::OFFSET) + by * self.slots(o), true);
        self.set_moving(o, true);
        if !o.flag(path_view::DRAGGING) {
            o.emit(path_view::DRAG_STARTED, &[]);
            o.set(path_view::DRAGGING, true);
        }
    }

    fn let_go(&self, o: &Obj, now_ms: Option<u64>) {
        let Some(p) = self.press.take() else { return };
        scene::set_keeps_grab(o, false);
        if o.flag(path_view::DRAGGING) {
            o.emit(path_view::DRAG_ENDED, &[]);
            o.set(path_view::DRAGGING, false);
        }
        if !p.drags {
            return;
        }
        let rested = now_ms.map_or(REST_MS, |t| t.saturating_sub(p.last_ms) as f64);
        let mean = p.samples.iter().sum::<f64>() / p.samples.len().max(1) as f64;
        let velocity = mean * (1.0 - rested / REST_MS).max(0.0);
        if velocity.abs() >= MINIMUM_VELOCITY {
            self.flick(o, velocity);
        } else {
            self.come_to_rest(o);
        }
    }
}

struct Moves;

impl Input for Moves {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        state(o).press.borrow().is_some() || state(o).press(o, e)
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        state(o).drag(o, e);
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        state(o).let_go(o, Some(e.time_ms));
    }

    fn canceled(&self, o: &Obj) {
        state(o).let_go(o, None);
    }

    fn filter(&self, o: &Obj, child: &Obj, e: &Pointer) -> bool {
        let s = state(o);
        let drags = || s.press.borrow().as_ref().is_some_and(|p| p.drags);
        let take = || {
            if let Some(scene) = scene::of(o) {
                scene.grab(e.id, o);
            }
        };
        if e.phase == Phase::Press {
            if s.press.borrow().is_none() {
                s.press(o, e);
            }
            // The press ended a movement, and isn't for what is under it.
            if drags() {
                take();
            }
            return drags();
        }
        if scene::keeps_grab(child) {
            s.let_go(o, None);
            return false;
        }
        // What takes the pointer away is the move after the one that went far enough.
        let was = drags();
        if e.phase == Phase::Move {
            s.drag(o, e);
            if was {
                take();
            }
        } else {
            s.let_go(o, Some(e.time_ms));
        }
        was
    }

    fn child_canceled(&self, o: &Obj, _: &Obj) {
        let id = state(o).press.borrow().as_ref().map(|p| p.id);
        if let Some(id) = id
            && scene::of(o).and_then(|s| s.grabber(id)).as_ref() != Some(o)
        {
            state(o).let_go(o, None);
        }
    }
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Part);
        focus::set_scope(o);
        scene::set_input(o, &Moves);
        scene::set_buttons(o, 1);
        scene::set_filters(o, true);
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            path_view::CURRENT_INDEX if o.is_complete() => {
                self.choose(o, value.number());
                None
            }
            path_view::OFFSET if o.is_complete() => {
                self.motion.take();
                self.set_offset(o, value.number(), true);
                None
            }
            path_view::ON_PATH if value.number() == o.num(slot) => None,
            path_view::ON_PATH => Some(Value::Number(value.number().max(1.0))),
            path_view::MODEL if o.is_complete() => {
                if self.own.has_equal(&o.get(slot), &value) {
                    return None;
                }
                self.stop(o);
                self.clear(o);
                o.set_quiet(slot, value);
                self.take_model(o);
                // Another model begins with its first row.
                for slot in [path_view::CURRENT_INDEX, path_view::OFFSET] {
                    if o.num(slot) != 0.0 {
                        o.set_quiet(slot, 0.0);
                        o.announce(slot);
                    }
                }
                self.start_over(o);
                o.announce(slot);
                None
            }
            path_view::PATH_SLOT if o.is_complete() => {
                if o.get(slot).same(&value) {
                    return None;
                }
                self.clear(o);
                self.names.take();
                o.set_quiet(slot, value);
                self.watch_path(o);
                self.regenerate(o);
                o.announce(slot);
                None
            }
            _ => Some(value),
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if o.num(slot) != -1.0 {
            o.set_quiet(slot, -1.0);
            self.regenerate(o);
            o.announce(slot);
        }
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if !o.is_complete() {
            if slot == path_view::MODEL && o.obj(slot).is_some() {
                self.take_model(o);
            }
            return;
        }
        match slot {
            path_view::DELEGATE => {
                self.clear(o);
                self.own.set_delegate(o.obj(slot));
                self.source().set_delegate(o.obj(slot));
                self.start_over(o);
            }
            path_view::HIGHLIGHT => self.make_highlight(o),
            path_view::RANGE => {
                self.regenerate(o);
                let count = self.count();
                if count > 0 && self.range(o).is_some() {
                    let index = o.num(path_view::CURRENT_INDEX);
                    self.move_to(o, count as f64 - index, o.num(path_view::MOVE_DURATION));
                }
            }
            path_view::ON_PATH => self.regenerate(o),
            path_view::RANGE_BEGIN | path_view::RANGE_END | path_view::CACHE => self.refill(o),
            path_view::INTERACTIVE if !o.flag(slot) => self.let_go(o, None),
            _ => {}
        }
    }

    fn complete(&self, o: &Obj) {
        self.own.set_delegate(o.obj(path_view::DELEGATE));
        self.take_model(o);
        self.watch_path(o);
        self.make_highlight(o);
        let count = self.count();
        if count > 0 && !self.is_strict(o) {
            o.set_quiet(path_view::OFFSET, whole(o.num(path_view::OFFSET), count));
        }
        self.start_over(o);
    }

    fn read(&self, _: &Obj, _: Slot) -> Value {
        Value::from(self.count())
    }

    fn leaving(&self, _: &Obj) {
        self.motion.take();
        self.glides.take();
    }

    fn destroyed(&self, _: &Obj) {
        let _ = (self.items.take(), self.current.take());
        self.own.clear();
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("PathView", &PATH_VIEW)]);
}
