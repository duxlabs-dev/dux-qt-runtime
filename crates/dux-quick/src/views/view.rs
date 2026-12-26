//! What `ListView` and `GridView` have in common.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::builtin::{self, QT_OBJECT};
use dux_engine::model::Change;
use dux_engine::models::delegates::{Delegates, Event, Instances, Listener, moved};
use dux_engine::{Mode, Native, Obj, Slot, Value, class};
use dux_scene::Point;

use crate::attached::mirrored;
use crate::flick::Bounds;
use crate::item::{self, Visual, is_item, set_parent_item, unwatch, watch};
use crate::polish;
use crate::views::grid::{GRID_ATTACHED, GRID_VIEW, grid_view};
use crate::views::highlight::Highlight;
use crate::views::list::{LIST_ATTACHED, is_list, list_view};
use crate::views::place::Shape;
use crate::views::scroll::{self, Axis, FLICKABLE, Scroll, content, viewport};
use crate::views::section::{Label, Pinned};
use crate::views::transit::Causes;

class! {
    pub VIEW "QQuickItemView": FLICKABLE, mod view {
        kind: Kind::Abstract("");
        state: |o| Rc::new(State::new(o));
        props {
            MODEL "model": Ty::Var;
            DELEGATE "delegate": Ty::Component;
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            CURRENT_INDEX "currentIndex": Ty::Int => Def::Num(-1.0);
            CURRENT_ITEM "currentItem": Ty::Object("Item"), flag::READONLY;
            NAVIGATION "keyNavigationEnabled": Ty::Bool => Def::Bool(true);
            WRAPS "keyNavigationWraps": Ty::Bool;
            CACHE "cacheBuffer": Ty::Int => Def::Num(320.0);
            BEFORE "displayMarginBeginning": Ty::Int;
            AFTER "displayMarginEnd": Ty::Int;
            DIRECTION "layoutDirection": Ty::Enum("LayoutDirection");
            EFFECTIVE_DIRECTION "effectiveLayoutDirection": Ty::Enum("LayoutDirection"), flag::READONLY;
            VERTICAL_DIRECTION "verticalLayoutDirection": Ty::Enum("VerticalLayoutDirection");
            HEADER "header": Ty::Component;
            HEADER_ITEM "headerItem": Ty::Object("Item"), flag::READONLY;
            FOOTER "footer": Ty::Component;
            FOOTER_ITEM "footerItem": Ty::Object("Item"), flag::READONLY;
            POPULATE "populate": Ty::Object("Transition");
            ADD "add": Ty::Object("Transition");
            ADD_DISPLACED "addDisplaced": Ty::Object("Transition");
            MOVE "move": Ty::Object("Transition");
            MOVE_DISPLACED "moveDisplaced": Ty::Object("Transition");
            REMOVE "remove": Ty::Object("Transition");
            REMOVE_DISPLACED "removeDisplaced": Ty::Object("Transition");
            DISPLACED "displaced": Ty::Object("Transition");
            HIGHLIGHT "highlight": Ty::Component;
            HIGHLIGHT_ITEM "highlightItem": Ty::Object("Item"), flag::READONLY;
            FOLLOWS "highlightFollowsCurrentItem": Ty::Bool => Def::Bool(true);
            RANGE "highlightRangeMode": Ty::Enum("HighlightRangeMode");
            RANGE_BEGIN "preferredHighlightBegin": Ty::Real, flag::RESET;
            RANGE_END "preferredHighlightEnd": Ty::Real, flag::RESET;
            MOVE_DURATION "highlightMoveDuration": Ty::Int => Def::Num(-1.0);
            REUSE "reuseItems": Ty::Bool;
        }
        methods {
            "positionViewAtIndex" => |o, a| {
                let n = |i: usize| a.get(i).map_or(f64::NAN, Value::number);
                let mode = At::from(n(1)).ok_or_else(|| dux_engine::Error::new("positionViewAtIndex: unknown mode"))?;
                if n(0) >= 0.0 && n(0) < state(o).count_now() as f64 {
                    state(o).position_view(o, n(0) as usize, mode);
                }
                Ok(Value::Undefined)
            };
            "positionViewAtBeginning" => |o, _| { state(o).position_view(o, 0, At::Top); Ok(Value::Undefined) };
            "positionViewAtEnd" => |o, _| {
                state(o).position_view(o, state(o).count_now().saturating_sub(1), At::Bottom);
                Ok(Value::Undefined)
            };
            "indexAt" => |o, a| Ok(state(o).row_at(o, point(a)).and_then(|s| s.index.get()).map_or(Value::Number(-1.0), Value::from));
            "itemAt" => |o, a| Ok(Value::object(state(o).row_at(o, point(a)).map(|s| s.item.clone())));
            "itemAtIndex" => |o, a| {
                let n = a.first().map_or(f64::NAN, Value::number);
                Ok(Value::object(if n >= 0.0 { state(o).row(n as usize).map(|s| s.item.clone()) } else { None }))
            };
            "forceLayout" => |o, _| {
                let s = state(o);
                if s.dirty.get() || !s.pending.borrow().is_empty() {
                    s.layout(o);
                }
                Ok(Value::Undefined)
            };
        }
        enums {
            "LayoutDirection" { LeftToRight = 0, RightToLeft = 1, VerticalTopToBottom = 0, VerticalBottomToTop = 1 }
            "VerticalLayoutDirection" { TopToBottom = 0, BottomToTop = 1 }
            "HighlightRangeMode" { NoHighlightRange = 0, ApplyRange = 1, StrictlyEnforceRange = 2 }
            "PositionMode" { Beginning = 0, Center = 1, End = 2, Visible = 3, Contain = 4, SnapPosition = 5 }
        }
    }
}

class! {
    /// What `ListView.` reaches on an item.
    pub ATTACHED "QQuickItemViewAttached": QT_OBJECT, mod attached {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Hold);
        props {
            VIEW "view": Ty::Object("Item"), flag::READONLY;
            IS_CURRENT "isCurrentItem": Ty::Bool, flag::READONLY;
            DELAY "delayRemove": Ty::Bool;
            SECTION "section": Ty::String, flag::READONLY;
            PREVIOUS "previousSection": Ty::String, flag::READONLY;
            NEXT "nextSection": Ty::String, flag::READONLY;
        }
        signals { ADD "add"; REMOVE "remove"; POOLED "pooled"; REUSED "reused"; }
    }
}

struct Hold;

impl Native for Hold {
    fn changed(&self, a: &Obj, slot: Slot, _: &Value) {
        if slot == attached::DELAY
            && !a.flag(slot)
            && let (Some(o), Some(i)) = (a.obj(attached::VIEW), a.parent())
        {
            state(&o).let_leave(&o, &i);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum At {
    Beginning,
    Center,
    End,
    Visible,
    Contain,
    Snap,
    /// With the header.
    Top,
    /// With the footer.
    Bottom,
}

impl At {
    fn from(n: f64) -> Option<Self> {
        let all = [Self::Beginning, Self::Center, Self::End, Self::Visible, Self::Contain, Self::Snap];
        all.get(n as usize).copied().filter(|_| n >= 0.0)
    }
}

/// Why the view scrolls.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Reason {
    #[default]
    Other,
    /// To keep the current item in sight.
    Current,
    User,
    /// To show another row.
    Position,
}

/// A row that has an item.
pub struct Shown {
    pub item: Obj,
    /// `None` once its row is gone.
    pub index: Cell<Option<usize>>,
    /// Where it begins, with its section's label.
    pub pos: Cell<f64>,
    pub label: RefCell<Option<Rc<Label>>>,
    watch: Cell<Option<u64>>,
    hidden: Cell<bool>,
    label_hidden: Cell<bool>,
    /// Items of removed rows that asked to stay, in the space before this one.
    before: RefCell<Vec<Rc<Shown>>>,
    /// Where a transition takes it.
    pub target: Cell<Option<Point>>,
}

impl Shown {
    fn new(item: Obj, index: usize, pos: f64) -> Rc<Self> {
        Rc::new(Self {
            item,
            index: Cell::new(Some(index)),
            pos: Cell::new(pos),
            label: RefCell::default(),
            watch: Cell::default(),
            hidden: Cell::default(),
            label_hidden: Cell::default(),
            before: RefCell::default(),
            target: Cell::default(),
        })
    }

    fn label_size(&self, sh: &Shape) -> f64 {
        self.label.borrow().as_ref().map_or(0.0, |l| sh.size(&l.item))
    }

    /// What the items of removed rows before it take.
    fn delayed_size(&self, sh: &Shape) -> f64 {
        if sh.pitch.is_some() { 0.0 } else { space(&self.before.borrow(), sh) }
    }

    pub fn start_of_label(&self, sh: &Shape) -> f64 {
        self.pos.get() + self.delayed_size(sh)
    }

    pub fn start_of_item(&self, sh: &Shape) -> f64 {
        self.start_of_label(sh) + self.label_size(sh)
    }

    pub fn size(&self, sh: &Shape) -> f64 {
        sh.pitch.unwrap_or_else(|| self.delayed_size(sh) + self.label_size(sh) + sh.size(&self.item))
    }

    pub fn end(&self, sh: &Shape) -> f64 {
        self.pos.get() + self.size(sh)
    }

    fn cull(&self, on: bool) {
        if self.hidden.replace(on) != on && !self.item.is_destroyed() {
            item::hide(&self.item, on);
        }
    }

    pub fn cull_label(&self, l: &Label, on: bool) {
        if self.label_hidden.replace(on) != on {
            item::hide(&l.item, on);
        }
    }
}

fn space(all: &[Rc<Shown>], sh: &Shape) -> f64 {
    all.iter().map(|s| sh.size(&s.item) + sh.spacing).sum()
}

pub struct State {
    own: Delegates,
    source: RefCell<Rc<dyn Instances>>,
    listener: Listener,
    /// The rows with items for being near, in order and without a gap.
    rows: RefCell<Vec<Rc<Shown>>>,
    /// The row that would come first and its place, while there are none.
    base: Cell<(usize, f64)>,
    /// Of the rows with items: what the others are taken to have.
    average: Cell<f64>,
    /// What `count` was when it was told last.
    count: Cell<usize>,
    /// Its item stays wherever the view scrolls.
    pub current: RefCell<Option<Rc<Shown>>>,
    /// Someone wants no current item.
    cleared: Cell<bool>,
    pending: RefCell<Vec<Change>>,
    dirty: Cell<bool>,
    laying: Cell<bool>,
    filling: Cell<bool>,
    following: Cell<bool>,
    pub reason: Cell<Reason>,
    /// The row being made ahead of time.
    requested: Cell<Option<usize>>,
    /// The timer until rows out of sight are made.
    waiting: Cell<Option<u64>>,
    pub highlight: RefCell<Option<Rc<Highlight>>>,
    pub pinned: RefCell<Pinned>,
    /// Items of rows that are gone, for a transition or because they asked for it.
    pub leaving: RefCell<Vec<Rc<Shown>>>,
    /// Those of them that keep the space after the last row.
    tail: RefCell<Vec<Rc<Shown>>>,
}

pub fn state(o: &Obj) -> &State {
    o.state().expect("a view has its state")
}

fn point(a: &[Value]) -> Point {
    let n = |i: usize| a.get(i).map_or(f64::NAN, Value::number);
    Point::new(n(0), n(1))
}

/// The attached object of a view's item.
pub fn attached(o: &Obj, item: &Obj) -> Obj {
    item.attached(if o.is_class(&GRID_VIEW) { &GRID_ATTACHED } else { &LIST_ATTACHED })
}

/// Goes on from the current index.
pub fn step(o: &Obj, by: i64) {
    let (at, count) = (o.num(view::CURRENT_INDEX) as i64, state(o).count_now() as i64);
    let to = at + by;
    if count == 0 {
        return;
    }
    let to = if (0..count).contains(&to) {
        to
    } else if o.flag(view::WRAPS) {
        to.rem_euclid(count)
    } else {
        return;
    };
    o.set(view::CURRENT_INDEX, to as f64);
}

struct Part;

impl Visual for Part {
    fn polish(&self, o: &Obj) {
        let s = state(o);
        if s.dirty.get() || !s.pending.borrow().is_empty() {
            s.layout(o);
        }
    }
}

impl Scroll for Part {
    fn bounds(&self, o: &Obj, axis: Axis) -> Option<Bounds> {
        let sh = Shape::of(o);
        (axis == sh.axis).then(|| state(o).bounds(o, &sh))
    }

    fn moved(&self, o: &Obj, axis: Axis) {
        if o.is_complete() && axis == Shape::of(o).axis {
            state(o).scrolled(o);
        }
    }

    fn placed(&self, o: &Obj) {
        let s = state(o);
        s.reason.set(Reason::Other);
        s.stop_highlight();
    }
}

impl State {
    fn new(o: &Obj) -> Self {
        let me = o.downgrade();
        let listener: Listener = Rc::new(move |e| {
            if let Some(o) = me.upgrade() {
                state(&o).heard(&o, e);
            }
        });
        let own = Delegates::new(o);
        own.watch(&listener);
        Self {
            source: RefCell::new(Rc::new(own.clone())),
            own,
            listener,
            rows: RefCell::default(),
            base: Cell::default(),
            average: Cell::new(100.0),
            count: Cell::default(),
            current: RefCell::default(),
            cleared: Cell::default(),
            pending: RefCell::default(),
            dirty: Cell::default(),
            laying: Cell::default(),
            filling: Cell::default(),
            following: Cell::default(),
            reason: Cell::default(),
            requested: Cell::default(),
            waiting: Cell::default(),
            highlight: RefCell::default(),
            pinned: RefCell::default(),
            leaving: RefCell::default(),
            tail: RefCell::default(),
        }
    }

    pub fn source(&self) -> Rc<dyn Instances> {
        self.source.borrow().clone()
    }

    pub fn shown(&self) -> Vec<Rc<Shown>> {
        self.rows.borrow().clone()
    }

    fn count_now(&self) -> usize {
        self.source().count()
    }

    fn row(&self, index: usize) -> Option<Rc<Shown>> {
        self.rows.borrow().iter().find(|s| s.index.get() == Some(index)).cloned()
    }

    fn row_at(&self, o: &Obj, p: Point) -> Option<Rc<Shown>> {
        let _ = o;
        self.rows
            .borrow()
            .iter()
            .find(|s| {
                let g = item::geometry(&s.item);
                p.x >= g.x && p.x < g.x + g.w && p.y >= g.y && p.y < g.y + g.h
            })
            .cloned()
    }

    /// Lays out before the next frame.
    pub fn relayout(&self, o: &Obj) {
        if o.is_complete() {
            self.dirty.set(true);
            polish::request(o);
        }
    }

    // Items

    fn heard(&self, o: &Obj, e: &Event<'_>) {
        match e {
            Event::Rows(all) => {
                if o.is_complete() {
                    self.pending.borrow_mut().extend_from_slice(all);
                    polish::request(o);
                }
            }
            Event::Init(_, i) => self.adopt(o, i),
            Event::Made(at, _) => {
                if self.requested.get() == Some(*at) {
                    self.requested.set(None);
                    self.refill(o);
                }
            }
            Event::Pooled(i) => {
                item::hide(i, true);
                attached(o, i).emit(attached::POOLED, &[]);
            }
            Event::Reused(_, i) => {
                item::hide(i, false);
                attached(o, i).emit(attached::REUSED, &[]);
            }
            Event::Leaving(_) => {}
        }
    }

    fn adopt(&self, o: &Obj, i: &Obj) {
        if !is_item(i) {
            return;
        }
        if i.parent().is_none() {
            i.set_parent(Some(o));
        }
        if i.num(item::item::Z) == 0.0 {
            i.set(item::item::Z, 1.0);
        }
        set_parent_item(i, Some(&content(o)));
        attached(o, i).set(attached::VIEW, o.clone());
    }

    fn make(&self, o: &Obj, index: usize, pos: f64, mode: Mode) -> Option<Rc<Shown>> {
        let i = self.source().object(index, mode)?;
        if !is_item(&i) {
            o.obj(view::DELEGATE).as_ref().unwrap_or(o).warn("Delegate must be of Item type");
            self.source().release(&i, false);
            return None;
        }
        // An item that existed before the view.
        if item::parent_item(&i).as_ref() != Some(&content(o)) {
            self.adopt(o, &i);
        }
        let s = Shown::new(i, index, pos);
        let me = o.downgrade();
        let id = watch(&s.item, move |i, c| {
            if let item::Change::Geometry(old) = c
                && let Some(o) = me.upgrade()
                && !state(&o).laying.get()
                && {
                    let sh = Shape::of(&o);
                    sh.pitch.is_none() && sh.size(i) != if sh.axis == Axis::X { old.w } else { old.h }
                }
            {
                state(&o).relayout(&o);
            }
        });
        s.watch.set(Some(id));
        self.update_section(o, &s);
        Some(s)
    }

    /// Lets go of an item that is no longer near.
    pub fn release(&self, o: &Obj, s: &Rc<Shown>) {
        if let Some(id) = s.watch.take()
            && !s.item.is_destroyed()
        {
            unwatch(&s.item, id);
        }
        s.cull(false);
        let label = s.label.take();
        if let Some(l) = label {
            l.end();
        }
        let current = self.current.borrow().as_ref().is_some_and(|c| c.item == s.item);
        self.source().release(&s.item, o.flag(view::REUSE) && !current && s.index.get().is_some());
    }

    /// Puts an item where its row is.
    pub fn put(&self, sh: &Shape, s: &Shown) {
        let Some(i) = s.index.get() else { return };
        item::set_position(&s.item, self.target(sh, s, i));
        self.put_label(sh, s);
    }

    pub fn put_label(&self, sh: &Shape, s: &Shown) {
        let label = s.label.borrow().clone();
        if let Some(l) = label {
            item::set_position(&l.item, sh.point(&l.item, 0, s.start_of_label(sh), sh.size(&l.item)));
        }
    }

    pub fn target(&self, sh: &Shape, s: &Shown, index: usize) -> Point {
        let size = sh.pitch.unwrap_or_else(|| sh.size(&s.item));
        sh.point(&s.item, index, s.start_of_item(sh), size)
    }

    // Measures. All in positions, which grow from the first row on.

    /// Where what is in sight begins.
    pub fn position(&self, o: &Obj, sh: &Shape) -> f64 {
        sh.position(scroll::offset(o, sh.axis), viewport(o, sh.axis))
    }

    pub fn scroll_to(&self, o: &Obj, sh: &Shape, pos: f64) {
        scroll::move_to(o, sh.axis, sh.along(pos, viewport(o, sh.axis)));
    }

    fn typical(&self, sh: &Shape) -> f64 {
        sh.pitch.unwrap_or(self.average.get() + sh.spacing)
    }

    /// Where the first row is, or is taken to be.
    pub fn start(&self, sh: &Shape) -> f64 {
        self.start_of(sh, &self.rows.borrow())
    }

    fn start_of(&self, sh: &Shape, rows: &[Rc<Shown>]) -> f64 {
        let Some((first, i)) = rows.first().and_then(|s| Some((s, s.index.get()?))) else { return 0.0 };
        first.pos.get() - sh.line(i) as f64 * self.typical(sh)
    }

    fn end(&self, sh: &Shape) -> f64 {
        let count = self.count_now();
        if sh.pitch.is_some() {
            return self.start(sh) + sh.lines(count) as f64 * self.typical(sh);
        }
        let rows = self.rows.borrow();
        match rows.last().and_then(|s| Some((s, s.index.get()?))) {
            Some((s, i)) => {
                s.end(sh) + space(&self.tail.borrow(), sh) + count.saturating_sub(i + 1) as f64 * self.typical(sh)
            }
            None if count > 0 => count as f64 * self.typical(sh) - sh.spacing,
            None => 0.0,
        }
    }

    /// Where a row is, or is taken to be.
    pub fn position_of(&self, sh: &Shape, index: usize) -> f64 {
        if sh.pitch.is_some() {
            return self.start(sh) + sh.line(index) as f64 * self.typical(sh);
        }
        if let Some(s) = self.row(index) {
            return s.pos.get();
        }
        let rows = self.rows.borrow();
        let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
            return index as f64 * self.typical(sh);
        };
        match (first.index.get(), last.index.get()) {
            (Some(f), _) if index < f => first.pos.get() - (f - index) as f64 * self.typical(sh),
            (_, Some(l)) if index > l => last.end(sh) + sh.spacing + (index - l - 1) as f64 * self.typical(sh),
            _ => 0.0,
        }
    }

    fn end_of(&self, sh: &Shape, index: usize) -> f64 {
        match self.row(index) {
            Some(s) => s.end(sh),
            None => self.position_of(sh, index) + sh.pitch.unwrap_or(self.average.get()),
        }
    }

    fn part_size(&self, o: &Obj, sh: &Shape, slot: Slot) -> f64 {
        o.obj(slot).map_or(0.0, |i| sh.size(&i))
    }

    fn header_size(&self, o: &Obj, sh: &Shape) -> f64 {
        self.part_size(o, sh, view::HEADER_ITEM)
    }

    fn footer_size(&self, o: &Obj, sh: &Shape) -> f64 {
        self.part_size(o, sh, view::FOOTER_ITEM)
    }

    /// The part of the view for the highlight, when it has one, and whether it always is in there.
    pub fn range(&self, o: &Obj) -> Option<(f64, f64, bool)> {
        let (begin, end) = (o.num(view::RANGE_BEGIN), o.num(view::RANGE_END));
        let mode = o.num(view::RANGE);
        (mode != 0.0 && begin <= end).then_some((begin, end, mode == 2.0))
    }

    fn limits(&self, o: &Obj, sh: &Shape) -> (f64, f64) {
        let count = self.count_now();
        let (header, footer, size) = (self.header_size(o, sh), self.footer_size(o, sh), viewport(o, sh.axis));
        let (mut min, mut max) = (self.start(sh) - header, self.end(sh) - size);
        if let Some((begin, end, true)) = self.range(o)
            && count > 0
        {
            min = (min - begin).min(self.end_of(sh, 0) - end + 1.0);
            max = self.position_of(sh, count - 1) - begin;
            if begin != end {
                max = max.max(self.end(sh) - end);
            }
        }
        (min, (max + footer).max(min))
    }

    fn bounds(&self, o: &Obj, sh: &Shape) -> Bounds {
        let ((min, max), size) = (self.limits(o, sh), viewport(o, sh.axis));
        if sh.reversed { Bounds { min: -max - size, max: -min - size } } else { Bounds { min, max } }
    }

    fn update_extent(&self, o: &Obj, sh: &Shape) {
        let size = self.end(sh) - self.start(sh) + self.header_size(o, sh) + self.footer_size(o, sh);
        scroll::set_content_size(o, sh.axis, size);
        scroll::refresh(o);
    }

    // Rows that come into sight and go

    /// What is in sight, with the margins.
    fn sight(&self, o: &Obj, sh: &Shape) -> (f64, f64) {
        let from = self.position(o, sh);
        (from - o.num(view::BEFORE), from + viewport(o, sh.axis) + o.num(view::AFTER))
    }

    /// Whether a row is wanted that begins or ends at `pos`. The rows of a grid's line come one after the other while it
    /// scrolls, not all in one frame.
    fn wanted(sh: &Shape, index: usize, pos: f64, from: f64, to: f64, after: bool) -> bool {
        let Some(pitch) = sh.pitch else { return if after { pos <= to } else { pos > from } };
        let (lane, lanes) = ((index % sh.lanes) as f64, sh.lanes as f64);
        if after {
            pos <= to + pitch * (lanes - lane) / (lanes + 1.0)
        } else {
            pos - 1.0 >= from - pitch * (lane + 1.0) / (lanes + 1.0)
        }
    }

    /// Makes and drops items for where the view is.
    pub fn refill(&self, o: &Obj) {
        if !o.is_complete() || self.filling.replace(true) {
            return;
        }
        let sh = Shape::of(o);
        let (from, to) = self.sight(o, &sh);
        let cache = o.num(view::CACHE);
        let mut changed = self.extend(o, &sh, (from, to), cache, false);
        let dropped = self.trim(o, &sh, from - cache, to + cache);
        if cache > 0.0 && self.requested.get().is_none() {
            if changed {
                self.buffer_soon(o);
            } else if self.waiting.get().is_none() {
                changed = self.extend(o, &sh, (from - cache, to + cache), 0.0, true);
            }
        }
        if changed || dropped {
            self.measure(&sh);
        }
        self.filling.set(false);
        let count = self.count_now();
        if self.pending.borrow().is_empty() && self.count.replace(count) != count {
            self.update_extent(o, &sh);
            o.announce(view::COUNT);
        } else if changed || dropped {
            self.update_extent(o, &sh);
        }
        self.cull(o, &sh);
        if changed {
            self.show_parts(o, &sh);
        }
    }

    /// Rows out of sight are made a little later, so that they don't hold up what is in sight.
    fn buffer_soon(&self, o: &Obj) {
        if self.waiting.get().is_some() {
            return;
        }
        let me = o.downgrade();
        let id = o.engine().after(Duration::from_millis(16), move || {
            if let Some(o) = me.upgrade().filter(|o| !o.is_ending()) {
                state(&o).waiting.set(None);
                state(&o).refill(&o);
            }
        });
        self.waiting.set(Some(id));
    }

    fn measure(&self, sh: &Shape) {
        let rows = self.rows.borrow();
        if !rows.is_empty() && sh.pitch.is_none() {
            self.average.set((rows.iter().map(|s| s.size(sh)).sum::<f64>() / rows.len() as f64).round());
        }
    }

    fn extend(&self, o: &Obj, sh: &Shape, (from, to): (f64, f64), cache: f64, ahead: bool) -> bool {
        let count = self.count_now();
        let ends = {
            let rows = self.rows.borrow();
            let place = |s: &Rc<Shown>| Some((s.index.get()?, s.pos.get(), s.end(sh)));
            rows.first().and_then(place).zip(rows.last().and_then(place))
        };
        let (mut first, mut top, mut next, mut bottom) = match ends {
            Some(((f, top, _), (l, last, end))) => {
                (f, top, l + 1, if sh.pitch.is_some() { last } else { end + sh.spacing })
            }
            None => {
                let (i, p) = self.base.get();
                (i.min(count), p, i.min(count), p)
            }
        };
        let line = self.typical(sh);
        let mut changed = false;
        let far = bottom + line < from - cache || top - line > to + cache;
        if ends.is_some() && far && !ahead {
            // Farther than the next rows: start over about there.
            let by = match sh.pitch {
                Some(_) => ((from - self.start(sh)) / line).floor() - sh.line(next) as f64,
                None => ((from - bottom) / line).trunc(),
            };
            let to = match sh.pitch {
                Some(_) => (sh.line(next) as f64 + by).clamp(0.0, sh.lines(count) as f64) * sh.lanes as f64,
                None => (next as f64 + by).clamp(0.0, count as f64),
            } as usize;
            if to != next {
                let pos = match sh.pitch {
                    Some(_) => self.start(sh) + sh.line(to) as f64 * line,
                    None => bottom + (to as f64 - next as f64) * line,
                };
                self.forget_rows(o, to.min(count), pos);
                (first, top, next, bottom) = (to.min(count), pos, to.min(count), pos);
                changed = true;
            }
        }
        // A grid's line of a row, seen from the first or the last there is.
        let line_of = |at: f64, base: usize, i: usize| at + (sh.line(i) as f64 - sh.line(base) as f64) * line;
        let base = next.saturating_sub(usize::from(ends.is_some() && !changed));
        let mode = if ahead { Mode::Later } else { Mode::Now };
        while next < count {
            let pos = if sh.pitch.is_some() { line_of(bottom, base, next) } else { bottom };
            if !Self::wanted(sh, next, pos, from, to, true) {
                break;
            }
            let Some(s) = self.make(o, next, pos, mode) else {
                self.missed(next, ahead);
                break;
            };
            if sh.pitch.is_none() {
                bottom = pos + s.size(sh) + sh.spacing;
            }
            self.rows.borrow_mut().push(s.clone());
            self.put(sh, &s);
            next += 1;
            changed = true;
        }
        let base = first;
        while first > 0 && self.requested.get().is_none() {
            let i = first - 1;
            let end = if sh.pitch.is_some() { line_of(top, base, i) + line } else { top };
            if !Self::wanted(sh, i, end, from, to, false) {
                break;
            }
            let Some(s) = self.make(o, i, end, mode) else {
                self.missed(i, ahead);
                break;
            };
            let pos = if sh.pitch.is_some() { end - line } else { end - sh.spacing - s.size(sh) };
            s.pos.set(pos);
            top = pos;
            if sh.pitch.is_some() {
                top = line_of(pos, i, base);
            }
            self.rows.borrow_mut().insert(0, s.clone());
            self.put(sh, &s);
            first = i;
            changed = true;
        }
        changed
    }

    fn missed(&self, index: usize, ahead: bool) {
        // Or it can't be made at all.
        if ahead {
            self.requested.set(Some(index));
        }
    }

    fn forget_rows(&self, o: &Obj, index: usize, pos: f64) {
        self.base.set((index, pos));
        for s in self.rows.take() {
            self.release(o, &s);
        }
    }

    fn trim(&self, o: &Obj, sh: &Shape, from: f64, to: f64) -> bool {
        let extra = |s: &Shown, after: bool| match (sh.pitch, s.index.get()) {
            (Some(p), Some(i)) => {
                let (lane, lanes) = ((i % sh.lanes) as f64, sh.lanes as f64);
                if after {
                    s.pos.get() > to + p * (lanes - lane) / (lanes + 1.0)
                } else {
                    s.end(sh) - 1.0 < from - p * (lane + 1.0) / (lanes + 1.0)
                }
            }
            _ if after => s.pos.get() > to,
            _ => s.end(sh) < from,
        };
        let mut any = false;
        for after in [false, true] {
            loop {
                let gone = {
                    let mut rows = self.rows.borrow_mut();
                    let end = if after { rows.last() } else { rows.first() };
                    if rows.len() < 2 || !end.is_some_and(|s| extra(s, after)) {
                        break;
                    }
                    if after { rows.pop() } else { Some(rows.remove(0)) }
                };
                if let Some(s) = gone {
                    self.release(o, &s);
                }
                any = true;
            }
        }
        any
    }

    /// Rows made ahead of time aren't drawn.
    fn cull(&self, o: &Obj, sh: &Shape) {
        let (from, to) = self.sight(o, sh);
        for s in self.shown() {
            s.cull(s.end(sh) < from || s.pos.get() > to);
        }
        let current = self.current.borrow().clone();
        if let Some(c) = current {
            let row = c.index.get().and_then(|i| self.row(i));
            match row {
                Some(r) => {
                    c.pos.set(r.start_of_item(sh));
                    c.cull(false);
                }
                None => c.cull(c.end(sh) < from || c.pos.get() > to),
            }
        }
    }

    // Header and footer

    fn make_part(&self, o: &Obj, header: bool) {
        let (from, slot) = if header { (view::HEADER, view::HEADER_ITEM) } else { (view::FOOTER, view::FOOTER_ITEM) };
        let old = o.obj(slot);
        o.set_quiet(slot, Value::Null);
        if let Some(i) = &old {
            set_parent_item(i, None);
            i.retire();
        }
        let made = o.obj(from).and_then(|c| self.make_item(o, &c, 1.0));
        if let Some(i) = &made {
            let me = o.downgrade();
            watch(i, move |_, c| {
                if matches!(c, item::Change::Geometry(_))
                    && let Some(o) = me.upgrade()
                    && !state(&o).laying.get()
                {
                    let sh = Shape::of(&o);
                    state(&o).show_parts(&o, &sh);
                    state(&o).update_extent(&o, &sh);
                }
            });
            o.set(slot, i.clone());
        }
    }

    pub fn make_item(&self, o: &Obj, c: &Obj, z: f64) -> Option<Obj> {
        let made = builtin::make(c, None, |i| {
            i.set_parent(Some(o));
            if is_item(i) {
                if i.num(item::item::Z) == 0.0 {
                    i.set(item::item::Z, z);
                }
                set_parent_item(i, Some(&content(o)));
            }
        });
        match made {
            Ok(i) if is_item(&i) => Some(i),
            Ok(i) => {
                i.destroy();
                None
            }
            Err(e) => {
                o.engine().warn(&e);
                None
            }
        }
    }

    /// Places the header, the footer and the labels that stay in sight.
    pub fn show_parts(&self, o: &Obj, sh: &Shape) {
        let (from, size) = (self.position(o, sh), viewport(o, sh.axis));
        let (start, end) = (self.start(sh), self.end(sh));
        let mode = |slot| if is_list(o) { o.num(slot) } else { 0.0 };
        if let Some(h) = o.obj(view::HEADER_ITEM) {
            let len = sh.size(&h);
            let now = self.part_position(sh, &h, len);
            let at = match mode(list_view::HEADER_POSITIONING) {
                1.0 => from.max(start - len),
                2.0 => now.clamp(from - len, from).max(start - len),
                _ => start - len,
            };
            self.put_part(sh, &h, at, len);
        }
        if let Some(f) = o.obj(view::FOOTER_ITEM) {
            let len = sh.size(&f);
            let (now, last) = (self.part_position(sh, &f, len), from + size - len);
            let at = match mode(list_view::FOOTER_POSITIONING) {
                1.0 => last.min(end),
                2.0 => now.clamp(last, last + len).min(end),
                _ => end,
            };
            self.put_part(sh, &f, at, len);
        }
        self.follow_sections(o);
    }

    fn part_position(&self, sh: &Shape, i: &Obj, len: f64) -> f64 {
        let g = item::geometry(i);
        sh.position(if sh.axis == Axis::X { g.x } else { g.y }, len)
    }

    pub fn put_part(&self, sh: &Shape, i: &Obj, pos: f64, len: f64) {
        let along = sh.along(pos, len);
        let g = item::geometry(i);
        item::set_position(i, if sh.axis == Axis::X { Point::new(along, g.y) } else { Point::new(g.x, along) });
    }

    // The current item

    fn set_index(&self, o: &Obj, index: f64) {
        o.set_quiet(view::CURRENT_INDEX, index);
        o.announce(view::CURRENT_INDEX);
    }

    fn mark(&self, o: &Obj, c: &Shown, on: bool) {
        if !c.item.is_destroyed() {
            attached(o, &c.item).set(attached::IS_CURRENT, on);
        }
    }

    fn update_current(&self, o: &Obj, index: f64) {
        let old_index = o.num(view::CURRENT_INDEX);
        let old = self.current.borrow().clone();
        if !(0.0..self.count_now() as f64).contains(&index) {
            if let Some(c) = old {
                self.mark(o, &c, false);
                self.current.take();
                self.set_index(o, index);
                o.set(view::CURRENT_ITEM, Value::Null);
                self.update_highlight(o);
                self.release(o, &c);
            } else if old_index != index {
                self.set_index(o, index);
            }
            return;
        }
        let i = index as usize;
        if old.as_ref().is_some_and(|c| c.index.get() == Some(i)) {
            self.update_highlight(o);
            return;
        }
        let sh = Shape::of(o);
        o.set_quiet(view::CURRENT_INDEX, index);
        let made = self.source().object(i, Mode::Now).filter(is_item).map(|item| {
            if item::parent_item(&item).as_ref() != Some(&content(o)) {
                self.adopt(o, &item);
            }
            let row = self.row(i);
            let c =
                Shown::new(item, i, row.as_ref().map_or_else(|| self.position_of(&sh, i), |r| r.start_of_item(&sh)));
            if row.is_none() {
                self.put(&sh, &c);
            }
            c
        });
        *self.current.borrow_mut() = made.clone();
        if let Some(c) = &old {
            self.mark(o, c, false);
        }
        if let Some(c) = &made {
            c.item.set(item::item::FOCUS, true);
            self.mark(o, c, true);
        }
        self.update_highlight(o);
        let before = o.get(view::CURRENT_ITEM);
        let item = Value::object(made.map(|c| c.item.clone()));
        o.set_quiet(view::CURRENT_ITEM, item.clone());
        if old_index != index {
            o.announce(view::CURRENT_INDEX);
        }
        if !before.same(&item) {
            o.announce(view::CURRENT_ITEM);
        }
        if let Some(c) = old {
            self.release(o, &c);
        }
    }

    // Layout

    fn show_all(&self, o: &Obj, index: f64) {
        self.refill(o);
        self.reason.set(Reason::Current);
        self.update_current(o, index);
        self.reason.set(Reason::Other);
    }

    /// Starts over with other rows.
    fn clear(&self, o: &Obj) {
        self.pending.take();
        self.requested.set(None);
        for s in self.leaving.take() {
            self.release(o, &s);
        }
        self.tail.take();
        self.forget_rows(o, 0, 0.0);
        self.unpin();
        let current = self.current.take();
        if let Some(c) = current {
            self.source().release(&c.item, false);
            o.set(view::CURRENT_ITEM, Value::Null);
        }
        self.average.set(100.0);
    }

    fn to_start(&self, o: &Obj) {
        let sh = Shape::of(o);
        self.scroll_to(o, &sh, -self.header_size(o, &sh));
    }

    pub fn layout(&self, o: &Obj) {
        if !o.is_complete() || self.laying.replace(true) {
            return;
        }
        self.dirty.set(false);
        let sh = Shape::of(o);
        let causes = self.apply(o, &sh);
        if self.count_now() == 0 {
            self.forget_rows(o, 0, 0.0);
            self.to_start(o);
            self.update_extent(o, &sh);
            self.show_parts(o, &sh);
            self.transit(o, &sh, causes);
            self.laying.set(false);
            return;
        }
        self.line_up(o, &sh);
        self.refill(o);
        self.update_highlight(o);
        if !scroll::is_moving(o) && !self.is_following() {
            self.fix(o, &sh);
            self.refill(o);
        }
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
        self.transit(o, &sh, causes);
        self.laying.set(false);
        if self.dirty.get() {
            polish::request(o);
        }
    }

    /// The rows after the first follow it, whatever their sizes are now.
    fn line_up(&self, o: &Obj, sh: &Shape) {
        let rows = self.shown();
        let Some(first) = rows.first() else { return };
        let (base, at) = (first.index.get().unwrap_or(0), first.pos.get());
        let mut pos = at;
        for s in &rows {
            if let (Some(p), Some(i)) = (sh.pitch, s.index.get()) {
                pos = at + (sh.line(i) - sh.line(base)) as f64 * p;
            }
            s.pos.set(pos);
            pos = s.end(sh) + sh.spacing;
        }
        self.measure(sh);
        self.cull(o, sh);
    }

    /// Back to where the view may rest.
    pub fn fix(&self, o: &Obj, sh: &Shape) {
        let current = self.current.borrow().clone();
        if let (Some((begin, _, true)), Some(c)) = (self.range(o), current) {
            let (min, max) = self.limits(o, sh);
            let at = (c.pos.get() - begin).min(max).max(min);
            if at != self.position(o, sh) {
                self.scroll_to(o, sh, at);
            }
            return;
        }
        scroll::settle(o, sh.axis);
    }

    /// Takes in what changed in the model.
    fn apply(&self, o: &Obj, sh: &Shape) -> Causes {
        let changes = self.pending.take();
        let mut causes = Causes::default();
        if changes.is_empty() {
            return causes;
        }
        let from = self.position(o, sh);
        let old = self.rows.take();
        let anchor = old.iter().position(|s| s.end(sh) > from).unwrap_or(0);
        let was: Vec<_> = old.iter().map(|s| s.index.get().unwrap_or(0)).collect();
        let start = self.start_of(sh, &old);
        let mut at: Vec<(Option<usize>, bool)> = old.iter().map(|s| (s.index.get(), false)).collect();
        let current = self.current.borrow().clone();
        let mut now = current.as_ref().and_then(|c| c.index.get());
        let mut lost = 0;
        for c in &changes {
            for (i, taken) in &mut at {
                if let (Some(n), Change::Move { from, count, .. }) = (*i, c) {
                    *taken |= (*from..from + count).contains(&n);
                }
                *i = i.and_then(|n| moved(n, c));
            }
            if let Some(n) = now {
                now = moved(n, c);
                if let Change::Remove { at, .. } = c
                    && now.is_none()
                {
                    lost = *at;
                }
            }
            causes.note(c);
        }
        let count = self.count_now();
        old.iter().zip(&at).for_each(|(s, (i, _))| s.index.set(*i));
        // The row that keeps its place: the first in sight, or what follows when that one is gone.
        let place = old.get(anchor).map_or(0.0, |s| s.pos.get());
        let stays = |i: &usize| at[*i].0.is_some() && !at[*i].1;
        let kept = (anchor..old.len()).find(stays).map(|i| (i, place));
        let kept = kept.or_else(|| (0..anchor).rev().find(stays).map(|i| (i, old[i].pos.get())));
        let (mut index, pos) = match kept {
            Some((i, p)) => (at[i].0.unwrap_or(0), p),
            None => (old.get(anchor).map_or(0, |_| lost.min(count.saturating_sub(1))), place),
        };
        while index > 0 && causes.is_new(index - 1) {
            index -= 1;
        }
        let pos = match (sh.pitch, kept) {
            // A grid only moves by whole lines, the lanes of its rows change.
            (Some(p), Some((i, _))) => {
                let by = (was[i] as f64 - at[i].0.unwrap_or(0) as f64) / sh.lanes as f64;
                start + (by.trunc() + sh.line(index) as f64) * p
            }
            _ => pos,
        };
        let order = old.clone();
        let (gone, left): (Vec<_>, Vec<_>) = old.into_iter().zip(was).partition(|(s, _)| s.index.get().is_none());
        let mut left: BTreeMap<usize, _> = left.into_iter().filter_map(|(s, _)| Some((s.index.get()?, s))).collect();
        self.base.set((index.min(count), pos));
        self.gather(o, sh, &mut left, &causes);
        for (s, _) in &gone {
            attached(o, &s.item).emit(attached::REMOVE, &[]);
        }
        self.keep_space(o, &order);
        for (s, was) in gone.into_iter().rev() {
            self.dismiss(o, s, was, &mut causes);
        }
        let rows = self.shown();
        for s in rows.iter().filter(|s| s.index.get().is_some_and(|i| causes.is_added(i))) {
            attached(o, &s.item).emit(attached::ADD, &[]);
        }
        rows.iter().for_each(|s| self.update_section(o, s));
        self.measure(sh);
        self.keep_current(o, current, now, lost);
        if self.count.replace(count) != count {
            o.announce(view::COUNT);
        }
        for s in left.into_values() {
            self.release(o, &s);
        }
        causes
    }

    /// Items of removed rows that asked to stay go before the next row that is left.
    fn keep_space(&self, o: &Obj, old: &[Rc<Shown>]) {
        let mut held = Vec::new();
        for s in old {
            let before = s.before.take();
            held.extend(before);
            if s.index.get().is_some() {
                *s.before.borrow_mut() = std::mem::take(&mut held);
            } else if attached(o, &s.item).flag(attached::DELAY) {
                held.push(s.clone());
            }
        }
        self.tail.borrow_mut().splice(0..0, held);
    }

    /// The space of an item that may leave now.
    pub fn free_space(&self, o: &Obj, i: &Obj) {
        let other = |s: &Rc<Shown>| s.item != *i;
        self.tail.borrow_mut().retain(other);
        self.shown().iter().for_each(|s| s.before.borrow_mut().retain(other));
        self.relayout(o);
    }

    /// Lines up the rows that are left and the new ones between them, from the one that keeps its place.
    fn gather(&self, o: &Obj, sh: &Shape, left: &mut BTreeMap<usize, Rc<Shown>>, causes: &Causes) {
        let count = self.count_now();
        let (first, place) = self.base.get();
        let (from, to) = self.sight(o, sh);
        let cache = o.num(view::CACHE);
        let (from, to) = (from - cache, to + cache);
        let line_of = |i: usize| place + (sh.line(i) as f64 - sh.line(first) as f64) * self.typical(sh);
        let get = |i: usize, pos: f64, near: bool, left: &mut BTreeMap<usize, Rc<Shown>>| {
            let known = left.remove(&i);
            let s = match known {
                Some(s) => s,
                None if near && causes.is_new(i) => self.make(o, i, pos, Mode::Now)?,
                None => return None,
            };
            s.pos.set(pos);
            Some(s)
        };
        let mut pos = place;
        for i in first..count {
            if sh.pitch.is_some() {
                pos = line_of(i);
            }
            let near = Self::wanted(sh, i, pos, from, to, true);
            let Some(s) = get(i, pos, near, left) else { break };
            pos += s.size(sh) + sh.spacing;
            self.rows.borrow_mut().push(s);
        }
        let mut end = place;
        for i in (0..first).rev() {
            if sh.pitch.is_some() {
                end = line_of(i) + self.typical(sh);
            }
            let near = Self::wanted(sh, i, end, from, to, false);
            let Some(s) = get(i, end, near, left) else { break };
            end -= s.size(sh) + sh.spacing;
            s.pos.set(if sh.pitch.is_some() { line_of(i) } else { end });
            self.rows.borrow_mut().insert(0, s);
        }
    }

    /// The current index goes with its row.
    fn keep_current(&self, o: &Obj, current: Option<Rc<Shown>>, now: Option<usize>, lost: usize) {
        let count = self.count_now();
        let reason = self.reason.get();
        match (current, now) {
            (Some(c), Some(i)) => {
                if c.index.replace(Some(i)) != Some(i) {
                    self.set_index(o, i as f64);
                }
            }
            (Some(c), None) => {
                self.mark(o, &c, false);
                self.current.take();
                c.index.set(None);
                self.release(o, &c);
                if count == 0 {
                    o.set(view::CURRENT_ITEM, Value::Null);
                    self.set_index(o, -1.0);
                    self.update_highlight(o);
                } else {
                    let to = lost.min(count - 1) as f64;
                    self.reason.set(Reason::Current);
                    self.update_current(o, to);
                    self.reason.set(reason);
                }
            }
            (None, _) => {
                let index = o.num(view::CURRENT_INDEX);
                if count > 0 && !self.cleared.get() && index < count as f64 {
                    self.reason.set(Reason::Current);
                    self.update_current(o, index.max(0.0));
                    self.reason.set(reason);
                }
            }
        }
    }

    /// The content moved under the view.
    fn scrolled(&self, o: &Obj) {
        let sh = Shape::of(o);
        if self.count_now() == 0 && self.rows.borrow().is_empty() {
            self.show_parts(o, &sh);
            return;
        }
        if self.following.replace(true) {
            return;
        }
        if !self.pending.borrow().is_empty() && !self.laying.get() {
            self.layout(o);
        } else {
            self.refill(o);
        }
        self.cull(o, &sh);
        if scroll::is_moving(o) {
            self.reason.set(Reason::User);
        }
        if !matches!(self.reason.get(), Reason::Current | Reason::Position) {
            self.hold_highlight(o, &sh);
        }
        self.show_parts(o, &sh);
        self.following.set(false);
        if self.reason.get() == Reason::Current {
            self.correct_highlight(o);
        }
    }

    /// The row a position is in, in the lane of `like`.
    pub fn row_under(&self, sh: &Shape, pos: f64, like: usize) -> Option<usize> {
        if let Some(p) = sh.pitch {
            let line = ((pos - self.start(sh)) / p).round().max(0.0) as usize;
            return Some((line * sh.lanes + like % sh.lanes).min(self.count_now().checked_sub(1)?));
        }
        let rows = self.rows.borrow();
        let half = sh.spacing / 2.0;
        rows.iter().find(|s| s.end(sh) + half > pos).or(rows.last())?.index.get()
    }

    /// The offset nearest to `to` that the view may rest at.
    pub fn within(&self, o: &Obj, sh: &Shape, to: f64) -> f64 {
        let (min, max) = self.limits(o, sh);
        to.min(max).max(min)
    }

    pub fn choose_current(&self, o: &Obj, index: usize) {
        self.update_current(o, index as f64);
    }

    fn position_view(&self, o: &Obj, index: usize, at: At) {
        if self.dirty.get() || !self.pending.borrow().is_empty() {
            self.layout(o);
        }
        let count = self.count_now();
        if !o.is_complete() || count == 0 {
            return;
        }
        let index = index.min(count - 1);
        let sh = Shape::of(o);
        let size = viewport(o, sh.axis);
        self.reason.set(Reason::Position);
        self.stop_highlight();
        let now = self.position(o, &sh);
        if self.row(index).is_none() {
            // Those in sight may be again, and keep their items until then.
            let start = self.start(&sh);
            let pos = if index == 0 { 0.0 } else { self.position_of(&sh, index) };
            let start = if index == 0 { 0.0 } else { start };
            let old = self.rows.take();
            self.base.set(match sh.pitch {
                Some(_) => (sh.line(index) * sh.lanes, start + sh.line(index) as f64 * self.typical(&sh)),
                None => (index, pos),
            });
            let max = self.jump_limit(o, &sh, start, count);
            self.scroll_to(o, &sh, pos.min(max));
            self.refill(o);
            for s in old {
                self.release(o, &s);
            }
        }
        let (start, end) = (self.position_of(&sh, index), self.end_of(&sh, index));
        let to = match at {
            At::Beginning => start - if index == 0 { self.header_size(o, &sh) } else { 0.0 },
            At::Top => start - self.header_size(o, &sh),
            At::Center => start - (size - (end - start)) / 2.0,
            At::End => end - size + if index + 1 == count { self.footer_size(o, &sh) } else { 0.0 },
            At::Bottom => end - size + self.footer_size(o, &sh),
            At::Visible if start > now + size => end - size,
            At::Visible if end <= now => start,
            At::Visible => now,
            At::Contain => {
                let to = if end >= now + size { end - size } else { now };
                if start < to { start } else { to }
            }
            At::Snap => start - o.num(view::RANGE_BEGIN),
        };
        let (min, max) = self.limits(o, &sh);
        self.scroll_to(o, &sh, to.min(max).max(min));
        self.fix(o, &sh);
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
    }

    /// The last offset, as far as it can be told without any row.
    fn jump_limit(&self, o: &Obj, sh: &Shape, start: f64, count: usize) -> f64 {
        let end = match sh.pitch {
            Some(p) => start + sh.lines(count) as f64 * p,
            None => {
                let (i, pos) = self.base.get();
                pos + (count - i) as f64 * self.typical(sh) - sh.spacing
            }
        };
        (end - viewport(o, sh.axis) + self.footer_size(o, sh)).max(start - self.header_size(o, sh))
    }

    fn take_model(&self, o: &Obj) {
        let v = o.get(view::MODEL);
        let shared = v.as_object().and_then(|m| m.as_instances());
        self.own.set_model(if shared.is_some() { &Value::Null } else { &v });
        *self.source.borrow_mut() = match shared {
            Some(s) => {
                s.watch(&self.listener);
                s
            }
            None => Rc::new(self.own.clone()),
        };
    }

    fn set_model(&self, o: &Obj, v: Value) {
        self.clear(o);
        // Scrolls back before there is anything new to show.
        self.own.set_model(&Value::Null);
        *self.source.borrow_mut() = Rc::new(self.own.clone());
        self.to_start(o);
        o.set_quiet(view::MODEL, v);
        self.take_model(o);
        let count = self.count_now();
        if count == 0 {
            self.update_extent(o, &Shape::of(o));
            self.set_index(o, -1.0);
            self.count.set(0);
            self.update_highlight(o);
            self.show_parts(o, &Shape::of(o));
        } else {
            // The first row is a new current one, even where the last was the first.
            o.set_quiet(view::CURRENT_INDEX, -2.0);
            self.cleared.set(false);
            self.show_all(o, 0.0);
            self.show_parts(o, &Shape::of(o));
        }
        o.announce(view::COUNT);
        o.announce(view::MODEL);
    }

    /// The same rows from the start, laid out another way.
    fn regenerate(&self, o: &Obj) {
        let sh = Shape::of(o);
        let index = o.num(view::CURRENT_INDEX);
        self.clear(o);
        self.to_start(o);
        self.show_all(o, index);
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
    }

    fn direction_changed(&self, o: &Obj) {
        let rtl = o.num(view::DIRECTION) == 1.0;
        o.set(view::EFFECTIVE_DIRECTION, f64::from(u8::from(rtl != mirrored(o))));
    }
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Part);
        scroll::set_scroll(o, &Part);
        if o.is_class(&GRID_VIEW) {
            o.set_quiet(view::MOVE_DURATION, 150.0);
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            view::CURRENT_INDEX => {
                self.cleared.set(value.number() == -1.0);
                if !o.is_complete() {
                    return Some(value);
                }
                if !self.pending.borrow().is_empty() {
                    self.layout(o);
                }
                if value.number() != o.num(slot) {
                    self.reason.set(Reason::Current);
                    self.update_current(o, value.number());
                }
                None
            }
            view::MODEL if o.is_complete() => {
                if !o.get(slot).same(&value) {
                    self.set_model(o, value);
                }
                None
            }
            _ => Some(value),
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        o.set(slot, 0.0);
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == view::DIRECTION {
            self.direction_changed(o);
        }
        if !o.is_complete() {
            if slot == view::MODEL && o.obj(slot).is_some() {
                self.take_model(o);
                o.announce(view::COUNT);
            }
            return;
        }
        let sh = Shape::of(o);
        match slot {
            view::DELEGATE => {
                self.clear(o);
                self.own.set_delegate(o.obj(slot));
                self.source().set_delegate(o.obj(slot));
                self.pending.take();
                self.show_all(o, o.num(view::CURRENT_INDEX));
                self.update_extent(o, &sh);
                self.show_parts(o, &sh);
            }
            view::HEADER | view::FOOTER => {
                let at_start = self.position(o, &sh) <= self.limits(o, &sh).0;
                self.make_part(o, slot == view::HEADER);
                self.show_parts(o, &sh);
                self.update_extent(o, &sh);
                if at_start {
                    scroll::settle(o, sh.axis);
                }
            }
            view::HIGHLIGHT => {
                self.make_highlight(o);
                self.update_highlight(o);
            }
            view::FOLLOWS => {
                if o.flag(slot) {
                    self.update_highlight(o);
                } else {
                    self.stop_highlight();
                }
            }
            view::RANGE | view::RANGE_BEGIN | view::RANGE_END => {
                self.update_extent(o, &sh);
                self.fix(o, &sh);
            }
            view::CACHE => {
                self.refill(o);
            }
            view::DIRECTION | view::VERTICAL_DIRECTION => {
                self.regenerate(o);
            }
            view::BEFORE | view::AFTER | item::item::WIDTH | item::item::HEIGHT => self.relayout(o),
            s if s >= crate::views::scroll::FLICKABLE.slot_count() + VIEW.props.len() => {
                if is_list(o) && matches!(s, list_view::HEADER_POSITIONING | list_view::FOOTER_POSITIONING) {
                    self.show_parts(o, &sh);
                } else if s == if is_list(o) { list_view::ORIENTATION } else { grid_view::FLOW } {
                    let other = if sh.axis == Axis::X { Axis::Y } else { Axis::X };
                    scroll::move_to(o, other, 0.0);
                    scroll::set_content_size(o, other, -1.0);
                    self.regenerate(o);
                } else if !is_list(o) || s == list_view::SPACING {
                    self.relayout(o);
                }
            }
            _ => {}
        }
    }

    fn complete(&self, o: &Obj) {
        let sh = Shape::of(o);
        self.direction_changed(o);
        self.own.set_delegate(o.obj(view::DELEGATE));
        self.take_model(o);
        self.make_part(o, false);
        self.make_part(o, true);
        self.update_extent(o, &sh);
        self.to_start(o);
        if self.count_now() == 0 {
            self.show_parts(o, &sh);
            return;
        }
        let index = o.num(view::CURRENT_INDEX);
        self.show_all(o, if index < 0.0 && !self.cleared.get() { 0.0 } else { index });
        self.fix(o, &sh);
        self.show_parts(o, &sh);
        self.populate(o, &sh);
        o.announce(view::COUNT);
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        if slot == view::COUNT { Value::from(self.count_now()) } else { Value::Undefined }
    }

    fn leaving(&self, o: &Obj) {
        self.stop_highlight();
        if let Some(id) = self.waiting.take() {
            o.engine().cancel(id);
        }
    }

    fn destroyed(&self, _: &Obj) {
        let _ = (self.rows.take(), self.leaving.take(), self.current.take(), self.highlight.take());
        self.own.clear();
    }
}
