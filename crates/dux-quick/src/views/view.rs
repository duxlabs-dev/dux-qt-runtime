//! What `ListView` and `GridView` have in common.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_engine::builtin::{self, QT_OBJECT};
use dux_engine::model::Change;
use dux_engine::models::access::{Access, Shared};
use dux_engine::models::delegates::{Delegates, Event, Instances, Listener, ModelSource, moved};
use dux_engine::{Mode, Native, Obj, Slot, Value, class};
use dux_scene::{KeyEvent, Point, Rect};
use smallvec::SmallVec;

use crate::attached::mirrored;
use crate::flick::Bounds;
use crate::focus;
use crate::item::{self, Visual, is_item, set_parent_item, unwatch, watch};
use crate::polish;
use crate::views::grid::{GRID_ATTACHED, GRID_VIEW, grid_view};
use crate::views::highlight::Highlight;
use crate::views::list::{LIST_ATTACHED, is_list, list_view};
use crate::views::place::Shape;
use crate::views::scroll::{self, Axis, Bridge, FLICKABLE, Scroll, Track, content, viewport};
use crate::views::section::{Label, Pinned, group};
use crate::views::transit::Causes;
use crate::views::{grid, list};

class! {
    pub VIEW "QQuickItemView": FLICKABLE, mod view {
        kind: Kind::Abstract("ItemView is an abstract base class.");
        state: |o| Rc::new(State::new(o));
        default: "data";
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
            ACCESS "delegateModelAccess": Ty::Enum("DelegateModelAccess"), flag::FINAL;
        }
        notify {
            "populateTransitionChanged" => "populate";
            "addTransitionChanged" => "add";
            "addDisplacedTransitionChanged" => "addDisplaced";
            "moveTransitionChanged" => "move";
            "moveDisplacedTransitionChanged" => "moveDisplaced";
            "removeTransitionChanged" => "remove";
            "removeDisplacedTransitionChanged" => "removeDisplaced";
            "displacedTransitionChanged" => "displaced";
        }
        methods {
            "positionViewAtIndex(int,int)" => |o, a| {
                let n = |i: usize| a.get(i).map_or(f64::NAN, Value::number);
                if a.len() < 2 {
                    return Err(dux_engine::Error::new("Insufficient arguments"));
                }
                // Qt ignores any other mode.
                let Some(mode) = At::from(n(1)) else { return Ok(Value::Undefined) };
                if n(0) >= 0.0 && n(0) < state(o).count_now() as f64 {
                    state(o).request_position(o, n(0) as usize, mode);
                }
                Ok(Value::Undefined)
            };
            "positionViewAtBeginning()" => |o, _| { state(o).request_position(o, 0, At::Top); Ok(Value::Undefined) };
            "positionViewAtEnd()" => |o, _| {
                state(o).request_position(o, state(o).count_now().saturating_sub(1), At::Bottom);
                Ok(Value::Undefined)
            };
            "indexAt(double,double)" => |o, a| Ok(state(o).row_at(o, point(a)).and_then(|s| s.index.get()).map_or(Value::Number(-1.0), Value::from));
            "itemAt(double,double)" => |o, a| Ok(Value::object(state(o).row_at(o, point(a)).map(|s| s.item.clone())));
            "itemAtIndex(int)" => |o, a| {
                state(o).finish_jump(o);
                let n = a.first().map_or(f64::NAN, Value::number);
                Ok(Value::object(if n >= 0.0 { state(o).row(n as usize).map(|s| s.item.clone()) } else { None }))
            };
            "forceLayout()" => |o, _| {
                let s = state(o);
                s.finish_jump(o);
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
            IS_CURRENT "isCurrentItem": Ty::Bool, flag::READONLY | flag::FINAL;
            DELAY "delayRemove": Ty::Bool, flag::FINAL;
            SECTION "section": Ty::String, flag::READONLY | flag::FINAL;
            PREVIOUS "previousSection": Ty::String, flag::READONLY | flag::FINAL;
            NEXT "nextSection": Ty::String, flag::READONLY | flag::FINAL;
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
            before: RefCell::default(),
            target: Cell::default(),
        })
    }

    fn label_size(&self, sh: &Shape) -> f64 {
        self.label.borrow().as_ref().map_or(0.0, |l| sh.size(&l.item))
    }

    /// What the items of removed rows before it take.
    #[inline]
    fn delayed_size(&self, sh: &Shape) -> f64 {
        if sh.pitch.is_some() { 0.0 } else { space(&self.before.borrow(), sh) }
    }

    pub fn start_of_label(&self, sh: &Shape) -> f64 {
        self.pos.get() + self.delayed_size(sh)
    }

    pub fn start_of_item(&self, sh: &Shape) -> f64 {
        self.start_of_label(sh) + self.label_size(sh)
    }

    // A grid asks this of each item in every layout, and has the answer at hand.
    #[inline]
    pub fn size(&self, sh: &Shape) -> f64 {
        match sh.pitch {
            Some(pitch) => pitch,
            None => self.size_in_list(sh),
        }
    }

    fn size_in_list(&self, sh: &Shape) -> f64 {
        self.delayed_size(sh) + self.label_size(sh) + sh.size(&self.item)
    }

    pub fn end(&self, sh: &Shape) -> f64 {
        self.pos.get() + self.size(sh)
    }

    fn cull(&self, on: bool) {
        if self.hidden.replace(on) != on && !self.item.is_destroyed() {
            item::hide(&self.item, on);
        }
    }
}

/// Whether rows came, went or moved.
fn is_structural(c: &Change) -> bool {
    matches!(c, Change::Insert { .. } | Change::Remove { .. } | Change::Move { .. })
}

fn space(all: &[Rc<Shown>], sh: &Shape) -> f64 {
    all.iter().map(|s| sh.size(&s.item) + sh.spacing).sum()
}

pub struct State {
    track: Track,
    own: Delegates,
    access: Shared,
    models: ModelSource,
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
    /// The view has no size, and no items for that.
    empty: Cell<bool>,
    /// Someone wants no current item.
    cleared: Cell<bool>,
    pending: RefCell<Vec<Change>>,
    dirty: Cell<bool>,
    /// Whether a changed distance waits for a layout with rows. Until then an empty view goes back to its start.
    unspaced: Cell<bool>,
    jump_pending: Cell<bool>,
    jump_target: Cell<Option<(usize, At)>>,
    laying: Cell<bool>,
    filling: Cell<bool>,
    for_frame: Cell<bool>,
    /// Counts how often all rows were taken away, which a handler of a new one can lead to.
    turn: Cell<u32>,
    /// Another model, delegate or direction ends the rows, whatever `reuseItems` says.
    clearing: Cell<bool>,
    /// And whether that happened while [`Self::extend`] made one.
    interrupted: Cell<bool>,
    pub following: Cell<bool>,
    pub reason: Cell<Reason>,
    /// The current index was set, and nothing was laid out since.
    chosen: Cell<bool>,
    /// The highlight is where the current item was only thought to be.
    pub guessed: Cell<bool>,
    /// The view itself got another size since the last layout.
    resized: Cell<bool>,
    /// Pending buffer row, its leading (or trailing) edge and which side it fills.
    requested: Cell<Option<(usize, f64, bool)>>,
    /// The timer until rows out of sight are made.
    waiting: Cell<Option<u64>>,
    /// They have waited, and don't again for another timer: one that never rests would keep them away.
    waited: Cell<bool>,
    /// After a direct jump Qt incubates after the visible range, even on a jump back.
    forward_cache: Cell<bool>,
    pub highlight: RefCell<Option<Rc<Highlight>>>,
    pub pinned: RefCell<Pinned>,
    /// Items of rows that are gone, for a transition or because they asked for it.
    pub leaving: RefCell<Vec<Rc<Shown>>>,
    /// Those of them that keep the space after the last row.
    tail: RefCell<Vec<Rc<Shown>>>,
    /// The sizes of the view and of all rows along the axis at the last layout.
    fitted: Cell<Option<(f64, f64)>>,
    /// The row a view that snaps was at before it got another size.
    held: Cell<Option<usize>>,
    /// The rows of the model before are on their way out.
    replacing: Cell<bool>,
    /// The rows are of a model that makes them itself, for others as well.
    shared: Cell<bool>,
}

pub fn state(o: &Obj) -> &State {
    o.state().expect("a view has its state")
}

/// A view of 0 by 0 shows nothing, one with a side does.
pub fn has_no_size(o: &Obj) -> bool {
    o.num(item::item::WIDTH) == 0.0 && o.num(item::item::HEIGHT) == 0.0
}

fn snap_mode(o: &Obj) -> f64 {
    o.num(if is_list(o) { list_view::SNAP } else { grid_view::SNAP })
}

fn snaps(o: &Obj) -> bool {
    snap_mode(o) != 0.0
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
        if by > 0 { 0 } else { count - 1 }
    } else {
        return;
    };
    o.set(view::CURRENT_INDEX, to as f64);
}

struct Part;

impl Visual for Part {
    fn polish(&self, o: &Obj) {
        let s = state(o);
        s.finish_jump(o);
        if s.guessed.take() {
            s.update_highlight(o);
        }
        if s.dirty.get() || !s.pending.borrow().is_empty() {
            s.for_frame.set(true);
            s.layout(o);
            s.for_frame.set(false);
        }
        s.chosen.set(false);
    }
}

static SCROLL: Bridge<Part> = Bridge(Part);

impl Scroll for Part {
    fn track<'a>(&self, o: &'a Obj) -> &'a Track {
        &state(o).track
    }

    fn snap(&self, o: &Obj, axis: Axis, from: f64, to: f64) -> Option<f64> {
        let sh = Shape::of(o);
        (axis == sh.axis).then(|| state(o).snap(o, &sh, from, to))?
    }

    fn bounds(&self, o: &Obj, axis: Axis, margins: [f64; 2]) -> Option<Bounds> {
        let sh = Shape::of(o);
        (axis == sh.axis).then(|| state(o).bounds(o, &sh, margins))
    }

    fn origin(&self, o: &Obj, axis: Axis) -> Option<f64> {
        let sh = Shape::of(o);
        let min = self.bounds(o, axis, [0.0; 2])?.min;
        let (s, size) = (state(o), viewport(o, axis));
        // Rows that don't fill a reversed view leave the space before them, which isn't content.
        let end = s.end(&sh) + s.footer_size(o, &sh);
        let is_short = sh.reversed && end - s.start(&sh) + s.header_size(o, &sh) < size;
        Some(if is_short { -end } else { min })
    }

    fn places(&self, o: &Obj) -> bool {
        // On its way to the current row it goes on from where it is.
        snaps(o) || state(o).is_following() || matches!(state(o).range(o), Some((_, _, true)))
    }

    fn returns_at_once(&self, o: &Obj, axis: Axis) -> bool {
        axis == Shape::of(o).axis
    }

    fn starts(&self, o: &Obj, axis: Axis) -> bool {
        !is_list(o) || axis == Shape::of(o).axis || axis == Axis::Y
    }

    fn moved(&self, o: &Obj, axis: Axis) {
        if o.is_complete() && axis == Shape::of(o).axis {
            state(o).scrolled(o);
        }
    }

    fn returns(&self, o: &Obj) -> bool {
        let (s, sh) = (state(o), Shape::of(o));
        s.fix(o, &sh);
        s.rest(o, &sh);
        true
    }

    fn placed(&self, o: &Obj) {
        let s = state(o);
        s.jump_target.set(None);
        s.reason.set(Reason::Other);
        s.stop_highlight();
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        if !e.pressed || !o.flag(view::NAVIGATION) || state(o).count_now() == 0 {
            return false;
        }
        if is_list(o) { list::key(o, e) } else { grid::key(o, e) }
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
        let own = Delegates::with_retirement(o, |row| {
            let view = row.parent();
            crate::scene::retire_row_after(row, |all| {
                if let Some(s) = view.as_ref().and_then(Obj::state::<Self>) {
                    s.take_out(row, all);
                }
            });
        });
        Self {
            track: Track::default(),
            models: ModelSource::new(&own, listener),
            own,
            access: Shared::new(view::ACCESS),
            rows: RefCell::default(),
            base: Cell::default(),
            average: Cell::new(100.0),
            count: Cell::default(),
            current: RefCell::default(),
            empty: Cell::default(),
            cleared: Cell::default(),
            pending: RefCell::default(),
            dirty: Cell::default(),
            unspaced: Cell::default(),
            jump_pending: Cell::default(),
            jump_target: Cell::default(),
            laying: Cell::default(),
            filling: Cell::default(),
            for_frame: Cell::default(),
            turn: Cell::default(),
            clearing: Cell::default(),
            interrupted: Cell::default(),
            following: Cell::default(),
            reason: Cell::default(),
            chosen: Cell::default(),
            guessed: Cell::default(),
            resized: Cell::default(),
            requested: Cell::default(),
            waiting: Cell::default(),
            waited: Cell::default(),
            forward_cache: Cell::default(),
            highlight: RefCell::default(),
            pinned: RefCell::default(),
            leaving: RefCell::default(),
            tail: RefCell::default(),
            fitted: Cell::default(),
            held: Cell::default(),
            replacing: Cell::default(),
            shared: Cell::default(),
        }
    }

    pub fn source(&self) -> Rc<dyn Instances> {
        self.models.get()
    }

    pub fn shown(&self) -> Vec<Rc<Shown>> {
        self.rows.borrow().clone()
    }

    pub fn count_now(&self) -> usize {
        self.source().count()
    }

    fn row(&self, index: usize) -> Option<Rc<Shown>> {
        self.rows.borrow().iter().find(|s| s.index.get() == Some(index)).cloned()
    }

    fn row_at(&self, o: &Obj, p: Point) -> Option<Rc<Shown>> {
        self.finish_jump(o);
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
                if !o.is_complete() {
                    return;
                }
                // The row that is being made moves with the others. If it is gone nobody makes it any more, and
                // waiting for it would keep all others away.
                if let Some((i, pos, after)) = self.requested.get() {
                    let i = all.iter().try_fold(i, moved);
                    self.requested.set(i.map(|i| (i, pos, after)));
                }
                if all.contains(&Change::Reset) {
                    return self.start_over(o);
                }
                // New values reach the rows without a layout, but can put them in another section.
                if self.pending.borrow().is_empty() && !all.iter().any(is_structural) && group(o).is_none() {
                    return;
                }
                self.pending.borrow_mut().extend_from_slice(all);
                polish::request(o);
            }
            Event::Init(at, i) => {
                self.adopt(o, i);
                // Frames come before it is ready, and it has no place yet.
                if is_item(i) && self.requested.get().is_some_and(|(row, _, _)| row == *at) {
                    item::hide_unplaced(i);
                }
            }
            Event::Made(at, _) => {
                if self.requested.get().is_some_and(|(i, _, _)| i == *at) {
                    self.requested.set(None);
                    // It is there, and lost if nobody takes it now.
                    self.refill_waited(o);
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
            // One of its own does that when it retires.
            Event::Leaving(i) if self.shared.get() && is_item(i) => {
                self.take_out(i, &i.owned_tree());
            }
            Event::Leaving(_) => {}
        }
    }

    /// The handlers of a row run outside of the view, except when it gets another model. Only done where someone can
    /// tell, as hiding its items takes about as long as ending them. `all` is what the row owns.
    fn take_out(&self, row: &Obj, all: &[Obj]) {
        if !self.replacing.get() && (row.may_be_heard(item::item::PARENT) || all.iter().any(item::notices_leaving)) {
            item::take_out(row);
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
        s.hidden.set(item::take_unplaced(&s.item));
        let me = o.downgrade();
        let id = watch(&s.item, move |i, c| {
            if let item::Change::Geometry(old) = c
                && let Some(o) = me.upgrade()
                && !state(&o).laying.get()
            {
                state(&o).resized(&o, i, old);
            }
        });
        s.watch.set(Some(id));
        self.update_section(o, &s);
        Some(s)
    }

    /// The first row makes room before itself when it is out of sight, so that those in sight stay where they are.
    fn resized(&self, o: &Obj, i: &Obj, old: Rect) {
        let sh = Shape::of(o);
        let (was, now) = (if sh.axis == Axis::X { old.w } else { old.h }, sh.size(i));
        if sh.pitch.is_some() || now == was {
            return;
        }
        let first = self.rows.borrow().first().filter(|s| s.item == *i).cloned();
        if let Some(s) = first.filter(|s| s.start_of_item(&sh) + was < self.position(o, &sh)) {
            // Qt moves the current one twice, for the row and for the current item.
            let times = if self.current.borrow().as_ref().is_some_and(|c| c.item == *i) { 2.0 } else { 1.0 };
            s.pos.set(s.pos.get() - times * (now - was));
            self.put(&sh, &s);
            scroll::refresh(o, &self.track, &Part, true);
        }
        self.relayout(o);
    }

    /// Lets go of an item that is no longer near.
    pub fn release(&self, o: &Obj, s: &Rc<Shown>) {
        if let Some(id) = s.watch.take()
            && !s.item.is_destroyed()
        {
            unwatch(&s.item, id);
        }
        s.cull(false);
        self.drop_label(s);
        let current = self.current.borrow().as_ref().is_some_and(|c| c.item == s.item);
        self.source().release(&s.item, o.flag(view::REUSE) && !current && !self.clearing.get());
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
        // As in Qt, x comes before y.
        if sh.axis == Axis::Y {
            self.show_lanes(o, sh);
        }
        scroll::move_to(o, &self.track, sh.axis, sh.along(pos, viewport(o, sh.axis)));
        if sh.axis == Axis::X {
            self.show_lanes(o, sh);
        }
    }

    fn typical(&self, sh: &Shape) -> f64 {
        sh.pitch.unwrap_or(self.average.get() + sh.spacing)
    }

    /// Where the first row is, or is taken to be.
    pub fn start(&self, sh: &Shape) -> f64 {
        self.start_of(sh, &self.rows.borrow())
    }

    fn start_of(&self, sh: &Shape, rows: &[Rc<Shown>]) -> f64 {
        // Without any row it stays where the last ones left it.
        let (i, pos) = rows.first().and_then(|s| Some((s.index.get()?, s.pos.get()))).unwrap_or(self.base.get());
        pos - sh.line(i) as f64 * self.typical(sh)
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
            None if count > 0 => self.start_of(sh, &rows) + count as f64 * self.typical(sh) - sh.spacing,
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
            // Without a size all of them are at 0.
            let start = self.start_of(sh, &rows);
            return if self.empty.get() { 0.0 } else { start + index as f64 * self.typical(sh) };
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

    pub fn header_size(&self, o: &Obj, sh: &Shape) -> f64 {
        self.part_size(o, sh, view::HEADER_ITEM)
    }

    pub fn footer_size(&self, o: &Obj, sh: &Shape) -> f64 {
        self.part_size(o, sh, view::FOOTER_ITEM)
    }

    /// The part of the view for the highlight, when it has one, and whether it always is in there.
    pub fn range(&self, o: &Obj) -> Option<(f64, f64, bool)> {
        let (begin, end) = (o.num(view::RANGE_BEGIN), o.num(view::RANGE_END));
        let mode = o.num(view::RANGE);
        (mode != 0.0 && begin <= end).then_some((begin, end, mode == 2.0))
    }

    fn limits(&self, o: &Obj, sh: &Shape) -> (f64, f64) {
        let (min, max) = self.ends(o, sh);
        (min, max.max(min))
    }

    /// Where the first and the last row are at the edges of the view, whether or not they fill it.
    fn ends(&self, o: &Obj, sh: &Shape) -> (f64, f64) {
        let count = self.count_now();
        let (header, footer, size) = (self.header_size(o, sh), self.footer_size(o, sh), viewport(o, sh.axis));
        let (mut min, mut max) = (self.start(sh) - header, self.end(sh) - size);
        if let Some((begin, end, true)) = self.range(o)
            && count > 0
        {
            min = (min - begin).min(self.end_of(sh, 0) - end);
            max = self.position_of(sh, count - 1) - begin;
            if begin != end {
                max = max.max(self.end(sh) - end);
            }
        }
        (min, max + footer)
    }

    fn bounds(&self, o: &Obj, sh: &Shape, [before, after]: [f64; 2]) -> Bounds {
        let ((min, max), size) = (self.ends(o, sh), viewport(o, sh.axis));
        let [before, after] = if sh.reversed { [after, before] } else { [before, after] };
        let min = min - before;
        let max = (max + after).max(min);
        if sh.reversed { Bounds { min: -max - size, max: -min - size } } else { Bounds { min, max } }
    }

    fn update_extent(&self, o: &Obj, sh: &Shape) {
        let size = self.end(sh) - self.start(sh) + self.header_size(o, sh) + self.footer_size(o, sh);
        // An offset out of the bounds stays, until there is another size.
        let settles = scroll::content_size(o, sh.axis) != size;
        scroll::resize(o, &self.track, &Part, sh.axis, size, settles);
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
        if !o.is_complete() || has_no_size(o) || self.filling.replace(true) {
            return;
        }
        let sh = Shape::of(o);
        let (from, to) = self.sight(o, &sh);
        let cache = o.num(view::CACHE);
        // A reversal or a smaller cache can evict the pending row even
        // when this move is too short to discard the whole visible set.
        if let Some((index, pos, after)) = self.requested.get()
            && (cache == 0. || !Self::wanted(&sh, index, pos, from - cache, to + cache, after))
        {
            self.cancel_buffer(o);
        }
        let waits = !self.pending.borrow().is_empty();
        let mut changed = self.extend(o, &sh, (from, to), cache, false);
        // Handlers of new rows changed the model or took the rows away: those in sight are made again.
        for _ in 0..100 {
            let first = self.rows.borrow().first().and_then(|s| Some((s.index.get()?, s.pos.get())));
            let has_changed = !waits && self.pending.borrow().iter().any(is_structural);
            if !self.interrupted.take() && !has_changed {
                break;
            }
            if has_changed {
                let changes = self.pending.take();
                if let Some(c) = self.current.borrow().as_ref() {
                    c.index.set(changes.iter().fold(c.index.get(), |i, c| moved(i?, c)));
                }
                let (i, pos) = first.unwrap_or_else(|| self.base.get());
                self.forget_rows(o, i.min(self.count_now()), pos);
            }
            let (from, to) = self.sight(o, &sh);
            changed |= self.extend(o, &sh, (from, to), cache, false);
        }
        let (from, to) = self.sight(o, &sh);
        let dropped = self.trim(o, &sh, from - cache, to + cache);
        if cache > 0.0 && self.requested.get().is_none() {
            // Visible rows always win. Don't submit speculative work if
            // a timer or deferred change will preempt the incubation slice.
            let is_soon = |due: Instant| due.saturating_duration_since(Instant::now()) < Duration::from_millis(4);
            if changed || !self.waited.get() && o.engine().next_due().is_some_and(is_soon) {
                self.buffer_soon(o);
            } else if self.waiting.get().is_none() {
                let start = if self.forward_cache.get() { from } else { from - cache };
                changed = self.extend(o, &sh, (start, to + cache), 0.0, true);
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
            // Let other timers in this frame move the viewport before starting an incubator.
            let Some(o) = me.upgrade() else { return };
            let pending = state(&o).waiting.get();
            o.engine().later(move || {
                if let Some(o) = me.upgrade().filter(|o| !o.is_ending())
                    && state(&o).waiting.get() == pending
                {
                    state(&o).waiting.set(None);
                    state(&o).refill_waited(&o);
                }
            });
        });
        self.waiting.set(Some(id));
    }

    fn refill_waited(&self, o: &Obj) {
        self.waited.set(true);
        self.refill(o);
        self.waited.set(false);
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
            let to = to.min(count);
            if to != next {
                let pos = match sh.pitch {
                    Some(_) => self.start(sh) + sh.line(to) as f64 * line,
                    None => bottom + (to as f64 - next as f64) * line,
                };
                self.forward_cache.set(!scroll::is_moving(o));
                // Nothing in the previous cache is still wanted after a distant jump.
                self.cancel_buffer(o);
                self.forget_rows(o, to, pos);
                (first, top, next, bottom) = (to, pos, to, pos);
                changed = true;
            }
        }
        let turn = self.turn.get();
        let is_over = |s: &Rc<Shown>| {
            let is_over = turn != self.turn.get();
            if is_over {
                self.interrupted.set(true);
                self.release(o, s);
            }
            is_over
        };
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
                self.missed(next, pos, true, ahead);
                break;
            };
            if is_over(&s) {
                return true;
            }
            if sh.pitch.is_none() {
                bottom = pos + s.size(sh) + sh.spacing;
            }
            self.rows.borrow_mut().push(s.clone());
            self.put(sh, &s);
            next += 1;
            changed = true;
        }
        let base = first;
        while first > 0 && (!ahead || self.requested.get().is_none()) {
            let i = first - 1;
            let end = if sh.pitch.is_some() { line_of(top, base, i) + line } else { top };
            if !Self::wanted(sh, i, end, from, to, false) {
                break;
            }
            let Some(s) = self.make(o, i, end, mode) else {
                self.missed(i, end, false, ahead);
                break;
            };
            if is_over(&s) {
                return true;
            }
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

    fn missed(&self, index: usize, pos: f64, after: bool, ahead: bool) {
        // Or it can't be made at all.
        if ahead {
            self.requested.set(Some((index, pos, after)));
        }
    }

    fn cancel_buffer(&self, o: &Obj) {
        if let Some(id) = self.waiting.take() {
            o.engine().cancel(id);
        }
        if let Some((index, _, _)) = self.requested.take() {
            // A shared DelegateModel may have another view waiting for the
            // same item. Only cancel incubation owned by this view.
            self.own.cancel(index);
        }
    }

    fn take_rows(&self) -> Vec<Rc<Shown>> {
        self.turn.set(self.turn.get().wrapping_add(1));
        self.rows.take()
    }

    fn forget_rows(&self, o: &Obj, index: usize, pos: f64) {
        self.base.set((index, pos));
        for s in self.take_rows() {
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
                    let gone = if after {
                        rows.len() - 1..rows.len()
                    } else {
                        // Those without a size go with the first one behind them that has one, as a filtered list hides
                        // rows at its top.
                        match rows.iter().position(|s| s.size(sh) != 0.0) {
                            Some(at) if at == 0 || extra(&rows[at], after) => 0..at + 1,
                            _ => break,
                        }
                    };
                    rows.drain(gone).collect::<SmallVec<[_; 1]>>()
                };
                gone.iter().rev().for_each(|s| self.release(o, s));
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

    fn make_parts(&self, o: &Obj, sh: &Shape) {
        for slot in [view::HEADER_ITEM, view::FOOTER_ITEM] {
            self.drop_part(o, slot);
        }
        // A header with a size moves a list, and that makes the footer before anyone hears of the header.
        let header = self.make_part(o, true);
        let late = is_list(o) && !sh.reversed && header.as_ref().is_some_and(|h| sh.size(h) > 0.0);
        if header.is_some() && !late {
            o.announce(view::HEADER_ITEM);
        }
        if self.make_part(o, false).is_some() {
            o.announce(view::FOOTER_ITEM);
        }
        if late {
            o.announce(view::HEADER_ITEM);
        }
    }

    fn drop_part(&self, o: &Obj, slot: Slot) {
        let old = o.obj(slot);
        o.set_quiet(slot, Value::Null);
        if let Some(i) = &old {
            set_parent_item(i, None);
            i.retire();
        }
    }

    /// Makes the header or the footer again, without telling.
    fn make_part(&self, o: &Obj, header: bool) -> Option<Obj> {
        let (from, slot) = if header { (view::HEADER, view::HEADER_ITEM) } else { (view::FOOTER, view::FOOTER_ITEM) };
        self.drop_part(o, slot);
        let made = o.obj(from).and_then(|c| self.make_item(o, &c, 1.0));
        o.set_quiet(slot, Value::object(made.clone()));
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
        }
        made
    }

    pub fn make_item(&self, o: &Obj, c: &Obj, z: f64) -> Option<Obj> {
        let made = builtin::make(c, None, |i| {
            i.set_parent(Some(o));
            if is_item(i) {
                if i.num(item::item::Z) == 0.0 {
                    i.set(item::item::Z, z);
                }
                set_parent_item(i, Some(&content(o)));
                attached(o, i).set(attached::VIEW, o.clone());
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
                2.0 => Bounds { min: from - len, max: from }.clamp(now).max(start - len),
                _ => start - len,
            };
            self.put_part(sh, &h, at, len);
        }
        if let Some(f) = o.obj(view::FOOTER_ITEM) {
            let len = sh.size(&f);
            let (now, last) = (self.part_position(sh, &f, len), from + size - len);
            let at = match mode(list_view::FOOTER_POSITIONING) {
                1.0 => last.min(end),
                2.0 => Bounds { min: last, max: last + len }.clamp(now).min(end),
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
            if item::take_unplaced(&item) {
                item::hide(&item, false);
            }
            let c = Shown::new(item, i, 0.0);
            if let Some(r) = self.row(i) {
                c.pos.set(r.start_of_item(&sh));
            } else {
                let is_above = self.rows.borrow().first().and_then(|s| s.index.get()).is_some_and(|first| i < first);
                // One above the rows ends where they begin, it tells its size already.
                let more = if is_above && sh.pitch.is_none() { self.average.get() - sh.size(&c.item) } else { 0.0 };
                c.pos.set(self.position_of(&sh, i) + more);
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
        if has_no_size(o) {
            // It goes again with the next layout.
            self.relayout(o);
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
        let was = self.clearing.replace(true);
        self.let_go(o);
        self.clearing.set(was);
        if !self.empty.get() {
            self.average.set(100.0);
        }
    }

    /// Releases every item.
    fn let_go(&self, o: &Obj) {
        self.jump_target.set(None);
        self.jump_pending.set(false);
        self.forward_cache.set(false);
        self.pending.take();
        self.cancel_buffer(o);
        for s in self.leaving.take() {
            self.release(o, &s);
        }
        self.tail.take();
        self.forget_rows(o, 0, 0.0);
        self.unpin();
        self.forget_labels();
        let current = self.current.take();
        if let Some(c) = current {
            self.source().release(&c.item, false);
            o.set(view::CURRENT_ITEM, Value::Null);
        }
        self.update_highlight(o);
    }

    fn to_start(&self, o: &Obj) {
        let sh = Shape::of(o);
        self.scroll_to(o, &sh, -self.header_size(o, &sh) - self.margins(o, &sh)[0]);
    }

    /// Before the first row and after the last.
    pub fn margins(&self, o: &Obj, sh: &Shape) -> [f64; 2] {
        let mut margins = scroll::margins(o, sh.axis);
        if sh.reversed {
            margins.reverse();
        }
        margins
    }

    pub fn layout(&self, o: &Obj) {
        if !o.is_complete() || self.laying.replace(true) {
            return;
        }
        self.dirty.set(false);
        let sh = Shape::of(o);
        if self.count_now() > 0 || !self.rows.borrow().is_empty() {
            self.unspaced.set(false);
        }
        if has_no_size(o) {
            self.empty.set(true);
            let current = self.current.borrow().clone();
            if let Some(c) = current {
                self.average.set(sh.size(&c.item));
            }
            self.let_go(o);
            self.pending.take();
            let count = self.count_now();
            if self.count.replace(count) != count {
                o.announce(view::COUNT);
            }
            self.update_extent(o, &sh);
            self.show_parts(o, &sh);
            self.laying.set(false);
            return;
        }
        let changed = self.pending.borrow().iter().any(is_structural);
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
        // Even one about to go is shown when its row has come.
        if (self.cleared.get() || self.empty.take()) && self.current.borrow().is_none() {
            let index = o.num(view::CURRENT_INDEX);
            if !self.cleared.get() || index >= 0.0 {
                self.update_current(o, index);
            }
        }
        self.place_current(&sh);
        self.lay_highlight(o, changed);
        let rests = !scroll::is_moving(o) && !self.is_following();
        if rests {
            self.fix(o, &sh);
            self.refill(o);
        }
        if self.is_highlight_elsewhere(o) {
            // It came back into sight, and to where it is.
            self.lay_highlight(o, true);
        }
        self.align(o, &sh, rests);
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
        self.transit(o, &sh, causes);
        self.laying.set(false);
        if self.dirty.get() {
            polish::request(o);
        }
    }

    /// The current item, when it is out of sight, goes along with the rows that are there.
    fn place_current(&self, sh: &Shape) {
        let current = self.current.borrow().clone();
        if let Some((c, i)) = current.and_then(|c| Some((c.clone(), c.index.get()?)))
            && self.row(i).is_none()
        {
            c.pos.set(self.position_of(sh, i));
            self.put(sh, &c);
        }
    }

    /// A highlight that jumps leaves the view where it is, whatever became of the rows, unless the current item itself
    /// got another size.
    fn lay_highlight(&self, o: &Obj, changed: bool) {
        let is_kept = self.resized.take() && self.is_settled(o);
        let follows = !is_kept && ((self.chosen.take() && !changed) || !self.jumps(o));
        let reason = self.reason.get();
        if !follows && reason == Reason::Current {
            self.reason.set(Reason::Other);
        }
        self.update_highlight(o);
        self.reason.set(reason);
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
        scroll::settle(o, &self.track, sh.axis);
    }

    /// To the edge of a row, in a view that snaps and isn't at either end.
    fn rest(&self, o: &Obj, sh: &Shape) {
        if !snaps(o) || matches!(self.range(o), Some((_, _, true))) {
            return;
        }
        let (now, b) = (scroll::offset(o, sh.axis), self.bounds(o, sh, [0.0; 2]));
        if now <= b.min || now >= b.max {
            return;
        }
        if let Some(to) = self.snap(o, sh, now, now).filter(|to| *to != now) {
            scroll::move_to(o, &self.track, sh.axis, to);
            self.refill(o);
        }
    }

    /// Notes the row at the edge ahead of a layout with another size, after which the offset is in another row.
    fn hold(&self, o: &Obj, sh: &Shape) {
        let had_size = self.fitted.get().is_some_and(|(view, _)| view > 0.0);
        if !had_size || !is_list(o) || !snaps(o) || self.held.get().is_some() {
            return;
        }
        let at = self.position(o, sh);
        let away = |s: &Rc<Shown>| (s.pos.get() - at).abs();
        let rows = self.rows.borrow();
        self.held.set(rows.iter().min_by(|a, b| away(a).total_cmp(&away(b))).and_then(|s| s.index.get()));
    }

    /// Puts a row at the edge again when the view or its rows got another size.
    fn align(&self, o: &Obj, sh: &Shape, rests: bool) {
        let held = self.held.take();
        let view = viewport(o, sh.axis);
        let fits = Some((view, self.end(sh) - self.start(sh)));
        if self.fitted.replace(fits) == fits || view <= 0.0 || !rests || !snaps(o) {
            return;
        }
        let strict = self.range(o).is_some_and(|(.., strict)| strict);
        if strict || self.reason.get() == Reason::Current {
            return;
        }
        let now = scroll::offset(o, sh.axis);
        let begin = self.range(o).map_or(0.0, |(begin, ..)| begin);
        let to = match held {
            Some(row) => Some(sh.along(self.within(o, sh, self.position_of(sh, row) - begin), view)),
            // Within the margin before the first row it stays, but goes to a header.
            None if now < self.bounds(o, sh, [0.0; 2]).min && self.header_size(o, sh) == 0.0 => None,
            None => self.snap(o, sh, now, now),
        };
        if let Some(to) = to.filter(|to| *to != now) {
            scroll::move_to(o, &self.track, sh.axis, to);
            self.refill(o);
        }
    }

    /// Takes in what changed in the model.
    fn apply(&self, o: &Obj, sh: &Shape) -> Causes {
        let changes = self.pending.take();
        let mut causes = Causes::default();
        if changes.is_empty() {
            return causes;
        }
        let from = self.position(o, sh);
        let old = self.take_rows();
        let mut anchor = old.iter().position(|s| s.end(sh) > from).unwrap_or(0);
        // Those without a size at the same place come with it.
        while sh.pitch.is_none() && anchor > 0 && old[anchor - 1].pos.get() == old[anchor].pos.get() {
            anchor -= 1;
        }
        let was: Vec<_> = old.iter().map(|s| s.index.get().unwrap_or(0)).collect();
        let start = self.start_of(sh, &old);
        let mut at: Vec<(Option<usize>, bool)> = old.iter().map(|s| (s.index.get(), false)).collect();
        let current = self.current.borrow().clone();
        let index = o.num(view::CURRENT_INDEX);
        // Without an item too: rows that come before it move it, even past the last.
        let mut now = match &current {
            Some(c) => c.index.get(),
            None => (index >= 0.0 && !self.cleared.get()).then_some(index as usize),
        };
        let mut lost = false;
        let mut is_none = current.is_none() && index < 0.0 && !self.cleared.get();
        let added = |c: &Change| match c {
            Change::Insert { count, .. } => *count as i64,
            Change::Remove { count, .. } => -(*count as i64),
            _ => 0,
        };
        let mut rows = self.count_now() as i64 - changes.iter().map(added).sum::<i64>();
        let was_none = rows == 0;
        for c in &changes {
            for (i, taken) in &mut at {
                if let (Some(n), Change::Move { from, count, .. }) = (*i, c) {
                    *taken |= (*from..from + count).contains(&n);
                }
                *i = i.and_then(|n| moved(n, c));
            }
            let was_empty = rows == 0;
            rows += added(c);
            if is_none && matches!(c, Change::Insert { .. } | Change::Move { .. }) {
                // Rows that come or move bring a first one.
                is_none = false;
                now = Some(0);
            } else if let Some(n) = now
                && !(was_empty && matches!(c, Change::Insert { .. }))
            {
                now = moved(n, c);
                if let Change::Remove { at, .. } = c
                    && now.is_none()
                {
                    lost = true;
                    now = Some((*at).min((rows - 1).max(0) as usize));
                }
            }
            causes.note(c);
        }
        let count = self.count_now();
        if was_none && count == 0 {
            // Rows that only came and went take nobody's choice from an empty view.
            now = None;
        }
        old.iter().zip(&at).for_each(|(s, (i, _))| s.index.set(*i));
        // The row that keeps its place: the first in sight, or what follows when that one is gone.
        let place = old.get(anchor).map_or(0.0, |s| s.pos.get());
        let stays = |i: &usize| at[*i].0.is_some() && !at[*i].1;
        let kept = (anchor..old.len()).find(stays).map(|i| (i, place));
        let kept = kept.or_else(|| (0..anchor).rev().find(stays).map(|i| (i, old[i].pos.get())));
        let (mut index, pos) = match kept {
            Some((i, p)) => (at[i].0.unwrap_or(0), p),
            None if sh.pitch.is_some() => {
                let first = (0..count).find(|i| causes.is_added(*i)).unwrap_or(0);
                (first, sh.line(first) as f64 * self.typical(sh))
            }
            None => {
                // New ones take the place of those in sight at the start, also when one that was out of sight is left
                // before them.
                let at_start = was.get(anchor) == Some(&0);
                let first = (0..count).find(|i| at_start && causes.is_new(*i)).unwrap_or(0);
                let place = old.first().map_or(0.0, |s| s.pos.get());
                if place > 0.0 || place < 0.0 && self.sight(o, sh).1 < 0.0 {
                    // A list that begins anew elsewhere than at 0 doesn't tell of its rows.
                    causes.start_over();
                    (first, place)
                } else {
                    (first, 0.0)
                }
            }
        };
        while index > 0 && causes.is_new(index - 1) {
            index -= 1;
        }
        let pos = match sh.pitch {
            Some(p) if !old.is_empty() => {
                let new: Vec<_> = at.iter().map(|(i, taken)| i.filter(|_| !taken)).collect();
                match grid::after_changes(sh, p, &was, &new, (start, from), count, &causes) {
                    Some((first, line)) => {
                        index = first;
                        start + line as f64 * p
                    }
                    None => pos,
                }
            }
            _ => pos,
        };
        let order = old.clone();
        let (gone, left): (Vec<_>, Vec<_>) = old.into_iter().zip(was).partition(|(s, _)| s.index.get().is_none());
        // One that moved before it went isn't told, and doesn't stay for a transition.
        let has_moved = |s: &Rc<Shown>| order.iter().zip(&at).any(|(o, (_, taken))| *taken && Rc::ptr_eq(o, s));
        let (dropped, gone): (Vec<_>, Vec<_>) = gone.into_iter().partition(|(s, _)| has_moved(s));
        let mut left: BTreeMap<usize, _> = left.into_iter().filter_map(|(s, _)| Some((s.index.get()?, s))).collect();
        self.base.set((index.min(count), pos));
        // A handler of a row can move the view, which then fills up once these are in line.
        let was_filling = self.filling.replace(true);
        for (s, _) in &gone {
            attached(o, &s.item).emit(attached::REMOVE, &[]);
        }
        self.gather(o, sh, &mut left, &causes);
        self.filling.set(was_filling);
        self.keep_space(o, &order);
        let rows = self.shown();
        let added = rows.iter().filter(|s| s.index.get().is_some_and(|i| causes.is_added(i)));
        if o.obj(view::ADD).is_none() {
            for s in added.clone() {
                self.put(sh, s);
            }
        }
        for s in added {
            attached(o, &s.item).emit(attached::ADD, &[]);
        }
        dropped.iter().rev().for_each(|(s, _)| self.release(o, s));
        for (s, was) in gone.into_iter().rev() {
            self.dismiss(o, s, was, &mut causes);
        }
        rows.iter().for_each(|s| self.update_section(o, s));
        self.measure(sh);
        // One chosen before there were rows comes after the count, but for the first.
        let waited = current.is_none() && !lost && now.is_some_and(|i| i > 0 && i as f64 == o.num(view::CURRENT_INDEX));
        let counted = || {
            if self.count.replace(count) != count {
                o.announce(view::COUNT);
            }
        };
        if waited {
            counted();
        }
        self.keep_current(o, current, now, lost);
        counted();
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
        let turn = self.turn.get();
        let (first, place) = self.base.get();
        let (from, to) = self.sight(o, sh);
        // A frame doesn't wait for those out of sight of a view that was empty.
        let cache = if self.for_frame.get() && left.is_empty() { 0.0 } else { o.num(view::CACHE) };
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
            if turn != self.turn.get() {
                return self.release(o, &s);
            }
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
            if turn != self.turn.get() {
                return self.release(o, &s);
            }
            end -= s.size(sh) + sh.spacing;
            s.pos.set(if sh.pitch.is_some() { line_of(i) } else { end });
            self.rows.borrow_mut().insert(0, s);
        }
    }

    /// The current index goes with its row.
    fn keep_current(&self, o: &Obj, current: Option<Rc<Shown>>, now: Option<usize>, lost: bool) {
        let count = self.count_now();
        match (current, now) {
            (Some(c), Some(i)) if !lost => {
                if c.index.replace(Some(i)) != Some(i) {
                    if self.cleared.get() {
                        o.set_quiet(view::CURRENT_INDEX, i as f64);
                    } else {
                        self.set_index(o, i as f64);
                    }
                }
            }
            (Some(c), _) => {
                self.mark(o, &c, false);
                self.current.take();
                c.index.set(None);
                self.release(o, &c);
                o.set(view::CURRENT_ITEM, Value::Null);
                if self.cleared.get() {
                    // There is about to be none.
                } else if count == 0 {
                    self.set_index(o, -1.0);
                    self.update_highlight(o);
                } else {
                    let reason = self.reason.get();
                    // To the first row it goes at once, but not from where that always is.
                    let first = now == Some(0) && self.position_of(&Shape::of(o), 0) != 0.0;
                    if self.is_instant(o) && !first {
                        self.reason.set(Reason::Other);
                    }
                    self.update_current(o, now.map_or(0.0, |i| i as f64));
                    self.reason.set(reason);
                }
            }
            (None, _) if count == 0 => {
                // One that was among the rows that went stays.
                if let Some(i) = now.filter(|i| !lost && *i as f64 != o.num(view::CURRENT_INDEX)) {
                    self.set_index(o, i as f64);
                }
            }
            (None, _) => {
                if let Some(i) = now {
                    // The view doesn't go to a row that only now is there.
                    if self.reason.get() == Reason::Current {
                        self.reason.set(Reason::Other);
                    }
                    self.update_current(o, i as f64);
                }
            }
        }
    }

    /// A row lookup or an explicit layout is a synchronization point.
    fn finish_jump(&self, o: &Obj) {
        if let Some((index, at)) = self.jump_target.take() {
            self.position_view(o, index, at);
        } else if self.jump_pending.take() {
            self.follow_scroll(o);
        }
    }

    // Don't put a whole viewport of construction on the presentation
    // path when the event queue is already drained. If another change
    // is due shortly, polish will still handle the final offset.
    fn prepare_jump(&self, o: &Obj) {
        polish::request(o);
        let me = o.downgrade();
        o.engine().after_turn(move || {
            let Some(o) = me.upgrade().filter(|o| !o.is_ending()) else { return };
            if o.engine()
                .next_due()
                .is_none_or(|due| due.saturating_duration_since(Instant::now()) >= Duration::from_millis(12))
            {
                state(&o).finish_jump(&o);
            }
        });
    }

    fn can_defer(&self, o: &Obj) -> bool {
        !self.following.get()
            && !self.laying.get()
            && !self.filling.get()
            && !scroll::is_moving(o)
            && self.pending.borrow().is_empty()
            && o.num(view::RANGE) == 0.
            && crate::scene::of(o).is_some_and(|s| s.is_visible())
    }

    /// Whether a row runs something when it ends, which then has its place among what else a jump does.
    fn tells_of_end(&self) -> bool {
        let row = self.rows.borrow().first().map(|s| s.item.clone());
        row.is_some_and(|o| o.runs_at_end())
    }

    /// Content offsets are observable immediately. A distant direct write
    /// can wait for polish to construct rows, so several writes in a turn
    /// never instantiate the intermediate viewports.
    fn scrolled(&self, o: &Obj) {
        // Finger events can be much more frequent than frames. Move the
        // content for every event, but populate and cull just once before
        // painting. Strict highlight ranges can change currentIndex now.
        if !self.laying.get()
            && crate::scene::of(o).is_some_and(|s| s.in_wheel() && s.is_visible())
            && !self.filling.get()
            && !self.following.get()
            && o.num(view::RANGE) == 0.
            && self.pending.borrow().is_empty()
        {
            self.reason.set(Reason::User);
            self.forward_cache.set(false);
            self.jump_target.set(None);
            if !self.jump_pending.replace(true) {
                self.cancel_buffer(o);
                polish::request(o);
            }
            return;
        }
        if self.reason.get() == Reason::Position && self.jump_target.get().is_some() && !scroll::is_moving(o) {
            return;
        }
        if self.unspaced.get() && !self.laying.get() && self.count_now() == 0 {
            self.relayout(o);
        }
        if self.reason.get() == Reason::Other && self.can_defer(o) {
            let sh = Shape::of(o);
            let (from, to) = self.sight(o, &sh);
            let rows = self.rows.borrow();
            let far =
                rows.first().zip(rows.last()).is_some_and(|(first, last)| last.end(&sh) < from || first.pos.get() > to);
            drop(rows);
            if self.jump_pending.get() || far && !self.tells_of_end() {
                self.cancel_buffer(o);
                if !self.jump_pending.replace(true) {
                    self.prepare_jump(o);
                }
                return;
            }
        }
        self.jump_target.set(None);
        self.jump_pending.set(false);
        self.follow_scroll(o);
    }

    /// The current row that comes back into sight is among others than its place was guessed from.
    fn find_highlight(&self, o: &Obj) {
        if !self.is_highlight_elsewhere(o) || matches!(self.range(o), Some((_, _, true))) {
            return;
        }
        let index = self.current.borrow().as_ref().and_then(|c| c.index.get());
        if index.is_some_and(|i| self.row(i).is_some()) {
            self.update_highlight(o);
        }
    }

    fn follow_scroll(&self, o: &Obj) {
        if scroll::is_moving(o) || self.reason.get() == Reason::Current {
            self.forward_cache.set(false);
        }
        let sh = Shape::of(o);
        // The first rows come with the next layout, and leave the offset.
        if self.rows.borrow().is_empty() && (self.count_now() == 0 || self.count.get() == 0) {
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
        } else {
            self.find_highlight(o);
        }
    }

    /// The row that begins nearest to a position, in the lane of `like`. None before the first and after the last.
    pub fn row_near(&self, sh: &Shape, pos: f64, like: usize) -> Option<usize> {
        if let Some(p) = sh.pitch {
            // In the middle between two it is the first.
            let line = ((pos - self.start(sh)) / p - 0.5).ceil().max(0.0) as usize;
            return Some(line * sh.lanes + like % sh.lanes).filter(|i| *i < self.count_now());
        }
        let rows = self.rows.borrow();
        let away = |s: &Rc<Shown>| (s.pos.get() - pos).abs();
        let near = rows.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
        near.index.get().filter(|_| pos >= rows[0].pos.get() && pos <= near.end(sh) + sh.spacing)
    }

    /// The offset nearest to `to` that the view may rest at.
    pub fn within(&self, o: &Obj, sh: &Shape, to: f64) -> f64 {
        let ((min, max), [before, after]) = (self.ends(o, sh), self.margins(o, sh));
        to.min(max + after).max(min - before)
    }

    /// Where a movement ends that would go on to `to`: at a row, for a view that snaps or keeps a row in its range.
    fn snap(&self, o: &Obj, sh: &Shape, from: f64, to: f64) -> Option<f64> {
        let mode = snap_mode(o);
        let range = self.range(o);
        if mode == 0.0 && !range.is_some_and(|(.., strict)| strict) {
            return None;
        }
        let begin = range.map_or(0.0, |r| r.0);
        let count = self.count_now();
        if count == 0 {
            return None;
        }
        let view = viewport(o, sh.axis);
        let (from, to, now) = (sh.position(from, view), sh.position(to, view), self.position(o, sh));
        // A flick goes at least a little further.
        let more = if to == now { 0.0 } else { (to - now).signum() * sh.pitch.unwrap_or(self.average.get()) / 4.0 };
        let (min, max) = self.limits(o, sh);
        let mut all: Vec<f64> = (0..count).step_by(sh.lanes).map(|i| self.position_of(sh, i) - begin).collect();
        if min < all[0] {
            all.insert(0, min);
        }
        let near = |pos: f64| (0..all.len()).min_by(|a, b| (all[*a] - pos).abs().total_cmp(&(all[*b] - pos).abs()));
        let mut at = near(to + more)?;
        if mode == 2.0 && to != now {
            // One further than where it began, if it is on its way at all.
            let first = near(from)?;
            at = at.clamp(first.saturating_sub(1), first + 1);
        }
        Some(sh.along(all.get(at)?.min(max).max(min), view))
    }

    pub fn choose_current(&self, o: &Obj, index: usize) {
        self.update_current(o, index as f64);
    }

    /// For Beginning only the leading edge matters. This is the same
    /// estimate used before measuring the row in position_view. Other
    /// modes can depend on the actual delegate height even for the first
    /// offset, so keep their synchronous measurement.
    pub fn show_first(&self, o: &Obj, index: usize) {
        if index < self.count_now() {
            self.request_position(o, index, At::Beginning)
        }
    }

    /// Otherwise a jump to the first row moves that row, or the current item to it, and can't wait: code sees their places.
    fn begins_at_0(&self, o: &Obj) -> bool {
        let is_current = self.current.borrow().as_ref().is_some_and(|c| c.index.get() == Some(0));
        !is_current && self.start(&Shape::of(o)) == 0.0
    }

    fn request_position(&self, o: &Obj, index: usize, at: At) {
        if matches!(at, At::Beginning | At::Top)
            && o.is_complete()
            && !self.dirty.get()
            && self.can_defer(o)
            && index < self.count_now()
            && self.row(index).is_none()
            && (index > 0 || self.begins_at_0(o))
            && !self.tells_of_end()
        {
            let sh = Shape::of(o);
            let pos = if index == 0 { -self.header_size(o, &sh) } else { self.position_of(&sh, index) };
            let size = viewport(o, sh.axis);
            let offset = sh.along(pos, size);
            // The first row starts over at 0.
            let offset = if index == 0 { offset } else { scroll::bounded(o, sh.axis, offset) };
            self.cancel_buffer(o);
            self.stop_highlight();
            self.reason.set(Reason::Position);
            self.jump_pending.set(false);
            if self.jump_target.replace(Some((index, at))).is_none() {
                self.prepare_jump(o);
            }
            scroll::move_to(o, &self.track, sh.axis, offset);
            self.land_highlight(o);
        } else {
            self.position_view(o, index, at);
        }
    }

    fn position_view(&self, o: &Obj, index: usize, at: At) {
        self.jump_target.set(None);
        self.jump_pending.set(false);
        if self.dirty.get()
            && self.resized.get()
            && self.rows.borrow().is_empty()
            && self.pending.borrow().is_empty()
            && index < self.count_now()
            && is_list(o)
            && !has_no_size(o)
        {
            self.base.set((index, 0.));
            return;
        }
        if self.dirty.get() || !self.pending.borrow().is_empty() {
            self.layout(o);
        }
        let count = self.count_now();
        if !o.is_complete() || count == 0 || has_no_size(o) {
            return;
        }
        let index = index.min(count - 1);
        let sh = Shape::of(o);
        let size = viewport(o, sh.axis);
        let is_strict = matches!(self.range(o), Some((_, _, true)));
        // A strict range has another current row wherever the view goes.
        self.reason.set(if is_strict { Reason::Other } else { Reason::Position });
        self.stop_highlight();
        let now = self.position(o, &sh);
        // As far as the rows of before tell where the end is.
        let last = self.limits(o, &sh).1 + self.margins(o, &sh)[1];
        if self.row(index).is_none() {
            self.forward_cache.set(!scroll::is_moving(o));
            // Those in sight may be again, and keep their items until then.
            let start = self.start(&sh);
            let pos = if index == 0 { 0.0 } else { self.position_of(&sh, index) };
            let start = if index == 0 { 0.0 } else { start };
            let old = self.take_rows();
            self.base.set(match sh.pitch {
                Some(_) => (sh.line(index) * sh.lanes, start + sh.line(index) as f64 * self.typical(&sh)),
                None => (index, pos),
            });
            self.scroll_to(o, &sh, pos.min(last));
            self.refill(o);
            for s in old {
                self.release(o, &s);
            }
        }
        let start = self.position_of(&sh, index);
        let length = self.row(index).map_or_else(|| sh.pitch.unwrap_or(self.average.get()), |s| s.size(&sh));
        let end = start + length;
        // Qt subtracts the viewport before adding the tile width. With fractional
        // tiles this can land just inside the limit, where snapping still applies.
        let trailing = start - size + length;
        let to = match at {
            At::Beginning => start,
            At::Top => start - self.header_size(o, &sh),
            At::Center => start - (size - (end - start)) / 2.0,
            At::End => trailing,
            At::Bottom => trailing + self.footer_size(o, &sh),
            At::Visible if start > now + size => trailing,
            At::Visible if end <= now => start,
            At::Visible => now,
            At::Contain => {
                let to = if end >= now + size { trailing } else { now };
                if start < to { start } else { to }
            }
            At::Snap => start - o.num(view::RANGE_BEGIN),
        };
        let offset = sh.along(to.min(last), size);
        scroll::move_to(o, &self.track, sh.axis, scroll::bounded(o, sh.axis, offset));
        self.land_highlight(o);
        self.show_lanes(o, &sh);
        self.fix(o, &sh);
        self.rest(o, &sh);
        self.find_highlight(o);
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
    }

    fn take_model(&self, o: &Obj) {
        let v = o.get(view::MODEL);
        self.access.follow(o, &v, &self.own);
        let shared = self.models.take(&v);
        self.shared.set(shared.is_some());
        // A model that has a delegate gives it to the view, and takes another from it.
        if let Some(d) = shared.and_then(|s| s.delegate()) {
            o.set_quiet(view::DELEGATE, d);
        }
    }

    /// The model has other rows now. Shows them from the start, or from where the current one is in sight.
    fn start_over(&self, o: &Obj) {
        self.clear(o);
        self.to_start(o);
        self.count.set(self.count_now());
        // Also when there are as many.
        o.announce(view::COUNT);
        self.make_all(o);
        let current = o.num(view::CURRENT_INDEX);
        if (0.0..self.count_now() as f64).contains(&current) {
            self.position_view(o, current as usize, At::Contain);
        }
        self.relayout(o);
    }

    /// After `clear`, for the same rows.
    fn make_all(&self, o: &Obj) {
        let sh = Shape::of(o);
        self.pending.take();
        self.show_all(o, o.num(view::CURRENT_INDEX));
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
    }

    fn set_model(&self, o: &Obj, v: Value) {
        self.replacing.set(true);
        self.clear(o);
        self.replacing.set(false);
        // Scrolls back before there is anything new to show.
        self.models.take(&Value::Null);
        self.shared.set(false);
        self.to_start(o);
        o.set_quiet(view::MODEL, v);
        self.take_model(o);
        let count = self.count_now();
        if count == 0 {
            self.update_extent(o, &Shape::of(o));
            self.set_index(o, -1.0);
            // The rows that come don't bring a current one, only another model or an index does.
            self.cleared.set(true);
            self.count.set(0);
            self.update_highlight(o);
            self.show_parts(o, &Shape::of(o));
        } else {
            // The first row is a new current one, even where the last was the first, and as many rows count anew.
            o.set_quiet(view::CURRENT_INDEX, -2.0);
            self.count.set(0);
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
        self.refill(o);
        self.update_current(o, index);
        self.update_extent(o, &sh);
        self.show_parts(o, &sh);
    }

    /// Lanes that go back from an edge have it in sight.
    fn show_lanes(&self, o: &Obj, sh: &Shape) {
        if sh.pitch.is_some() {
            let axis = sh.axis.other();
            let [before, after] = scroll::margins(o, axis);
            let to = sh.mirrored.map_or(-before, |end| end - viewport(o, axis) + after);
            scroll::move_to(o, &self.track, axis, to);
        }
    }

    fn direction_changed(&self, o: &Obj) {
        let rtl = o.num(view::DIRECTION) == 1.0;
        let direction = f64::from(u8::from(rtl != mirrored(o)));
        if direction == o.num(view::EFFECTIVE_DIRECTION) {
            return;
        }
        o.set_quiet(view::EFFECTIVE_DIRECTION, direction);
        if o.is_complete() {
            self.regenerate(o);
        }
        o.announce(view::EFFECTIVE_DIRECTION);
    }
}

/// The layout direction an item inherits may be another one.
pub(crate) fn mirror_changed(o: &Obj) {
    if o.is_class(&VIEW)
        && let Some(s) = o.state::<State>()
    {
        s.direction_changed(o);
    }
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Part);
        focus::set_scope(o);
        scroll::set_scroll(o, &SCROLL);
        scroll::set_direction(o, Axis::Y);
        if o.is_class(&GRID_VIEW) {
            o.set_quiet(view::MOVE_DURATION, 150.0);
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            grid_view::CELL_WIDTH | grid_view::CELL_HEIGHT if o.is_class(&GRID_VIEW) && value.number() <= 0.0 => None,
            view::CURRENT_INDEX => {
                let clears = value.number() == -1.0;
                if o.is_complete() && !self.pending.borrow().is_empty() {
                    self.cleared.set(clears);
                    self.layout(o);
                }
                self.cleared.set(clears);
                if !o.is_complete() {
                    return Some(value);
                }
                if value.number() != o.num(slot) {
                    self.reason.set(Reason::Current);
                    self.update_current(o, value.number());
                    self.chosen.set(true);
                    polish::request(o);
                }
                None
            }
            view::ACCESS => {
                if self.access.write(o, &o.get(view::MODEL), &value) && o.is_complete() {
                    self.clear(o);
                    self.own.set_access(Access::of(&value));
                    self.make_all(o);
                }
                None
            }
            view::MODEL if o.is_complete() => {
                if !self.own.has_equal(&o.get(slot), &value) {
                    self.set_model(o, value);
                }
                None
            }
            _ => {
                if self.reason.get() != Reason::Other
                    && self.track.is_given_again(o, slot, &value, || Shape::of(o).axis)
                {
                    // Whoever places the view where it is already wants it there too.
                    self.reason.set(Reason::Other);
                }
                Some(value)
            }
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
        if slot == if is_list(o) { list_view::ORIENTATION } else { grid_view::FLOW } {
            scroll::set_direction(o, Shape::of(o).axis);
        }
        if !o.is_complete() {
            if slot == view::MODEL {
                self.take_model(o);
                self.to_start(o);
                o.announce(view::COUNT);
            }
            if matches!(slot, item::item::WIDTH | item::item::HEIGHT) && Shape::of(o).reversed {
                self.to_start(o);
            }
            return;
        }
        let sh = Shape::of(o);
        match slot {
            // No earlier pool entry may get the next request after reuse
            // is disabled, even when it has the right model index.
            view::REUSE if !o.flag(slot) => self.source().drain(0),
            view::DELEGATE => {
                self.clear(o);
                self.own.set_delegate(o.obj(slot));
                self.source().set_delegate(o.obj(slot));
                self.make_all(o);
            }
            view::HEADER | view::FOOTER => {
                let at_start = self.position(o, &sh) <= self.limits(o, &sh).0;
                let header = slot == view::HEADER;
                if self.make_part(o, header).is_some() {
                    o.announce(if header { view::HEADER_ITEM } else { view::FOOTER_ITEM });
                }
                self.show_parts(o, &sh);
                self.update_extent(o, &sh);
                if at_start {
                    scroll::settle(o, &self.track, sh.axis);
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
            view::VERTICAL_DIRECTION => {
                self.regenerate(o);
            }
            item::item::WIDTH | item::item::HEIGHT => {
                self.hold(o, &sh);
                self.resized.set(true);
                if sh.mirrored.is_some() {
                    self.show_lanes(o, &sh);
                }
                self.relayout(o);
            }
            view::BEFORE | view::AFTER => self.relayout(o),
            // As many lanes as fit between them.
            s if scroll::is_margin(s) && sh.pitch.is_some() => self.relayout(o),
            s if s >= crate::views::scroll::FLICKABLE.slot_count() + VIEW.props.len() => {
                if is_list(o) && matches!(s, list_view::HEADER_POSITIONING | list_view::FOOTER_POSITIONING) {
                    self.show_parts(o, &sh);
                } else if s == if is_list(o) { list_view::ORIENTATION } else { grid_view::FLOW } {
                    scroll::move_to(o, &self.track, sh.axis.other(), 0.0);
                    scroll::set_content_size(o, &self.track, sh.axis.other(), -1.0);
                    // They start over at the other axis' edge.
                    self.clear(o);
                    self.make_parts(o, &sh);
                    self.regenerate(o);
                } else if !is_list(o) || s == list_view::SPACING {
                    // In a right-to-left grid the unused pixels are at the
                    // left. A cellWidth binding can settle after width did.
                    if s == grid_view::CELL_WIDTH && sh.axis == Axis::Y && sh.mirrored.is_some() {
                        self.show_lanes(o, &sh);
                    }
                    self.unspaced.set(true);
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
        self.make_parts(o, &sh);
        self.update_extent(o, &sh);
        self.to_start(o);
        self.show_lanes(o, &sh);
        let given =
            if is_list(o) { &[list_view::SPACING][..] } else { &[grid_view::CELL_WIDTH, grid_view::CELL_HEIGHT] };
        self.unspaced.set(given.iter().any(|&s| o.num(s) != if is_list(o) { 0.0 } else { 100.0 }));
        if self.count_now() == 0 {
            self.show_parts(o, &sh);
            return;
        }
        let index = o.num(view::CURRENT_INDEX);
        self.show_all(o, if index < 0.0 && !self.cleared.get() { 0.0 } else { index });
        if !has_no_size(o) {
            self.fix(o, &sh);
        }
        self.show_parts(o, &sh);
        self.populate(o, &sh);
        o.announce(view::COUNT);
        if snaps(o) {
            self.relayout(o);
        }
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        if slot == view::COUNT { Value::from(self.count_now()) } else { Value::Undefined }
    }

    fn leaving(&self, o: &Obj) {
        self.stop_highlight();
        self.cancel_buffer(o);
    }

    fn destroyed(&self, _: &Obj) {
        let _ = (self.rows.take(), self.leaving.take(), self.current.take(), self.highlight.take());
        self.own.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn containing_the_last_tile_snaps_only_inside_the_limit() {
        // Qt 6.12.1, four tiles spaced 5.2 apart in a 236-wide strip.
        for (width, expected) in [(62.9, 0.), (63., 31.6)] {
            let o = crate::fixture::create(format!(
                r#"import QtQuick
                ListView {{
                    width: 236; height: 50; spacing: 5.2
                    orientation: ListView.Horizontal
                    snapMode: ListView.SnapOneItem
                    model: 4
                    delegate: Item {{ width: {width}; height: 50 }}
                }}"#
            ));
            crate::polish::flush(o.engine());
            state(&o).position_view(&o, 3, At::Contain);
            let x = o.get_named("contentX").unwrap().number();
            assert!((x - expected).abs() < 0.001, "width {width}, got {x}");
        }
    }

    #[test]
    fn positioning_before_the_first_sized_layout_anchors_the_requested_row() {
        use crate::flickable::flickable::{CONTENT_Y, ORIGIN_Y};

        let o = crate::fixture::create(
            r#"import QtQuick
            ListView {
                model: 12
                spacing: 2
                delegate: Item { width: 200; height: 36 }
            }"#,
        );
        o.set(item::item::WIDTH, 200.);
        o.set(item::item::HEIGHT, 380.);
        let s = state(&o);
        for at in [At::Beginning, At::Contain] {
            s.request_position(&o, 3, at);
            assert_eq!(o.num(CONTENT_Y), 0.);
            assert!(s.row(3).is_none());
        }
        polish::ensure(&o);
        assert_eq!(s.row(3).unwrap().pos.get(), 0.);
        assert_eq!(o.num(ORIGIN_Y), -114.);
        assert_eq!(o.num(CONTENT_Y), -40.);
    }

    #[test]
    fn finger_events_move_content_but_only_fill_the_last_viewport() {
        use dux_scene::ScrollPhase;
        use dux_scene::{InputEvent, Modifiers, Size};
        for custom in [false, true].into_iter().skip(usize::from(cfg!(miri))) {
            let o = crate::fixture::create(
                r#"import QtQuick
            ListView {
                id: list
                width: 100; height: 60; cacheBuffer: 0; currentIndex: -1; model: 1000
                property int made: 0
                property bool custom: false
                WheelHandler {
                    enabled: list.custom
                    acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                    onWheel: event => {list.contentY -= event.pixelDelta.y; event.accepted = true}
                }
                delegate: Item {
                    width: 100; height: 20
                    Component.onCompleted: ++list.made
                }
            }"#,
            );
            let scene = crate::scene::Scene::new(o.engine());
            scene.set_visibility(2);
            set_parent_item(&o, Some(scene.content()));
            let s = state(&o);
            let made = || o.get_named("made").unwrap().number();
            let before = made();
            scene.set_size(Size::new(100., 60.));
            o.set(o.ty().slot(dux_engine::Atom::new("custom")).unwrap(), custom);
            let skip = if custom { 0 } else { 2 };
            for tick in 1..=5 {
                let event = InputEvent::Wheel {
                    pos: Point::new(1., 1.),
                    angle: Point::new(0., -200.),
                    pixels: Some(Point::new(0., -100.)),
                    phase: ScrollPhase::Update,
                    modifiers: Modifiers::NONE,
                    inverted: false,
                    time_ms: tick * 3,
                };
                scene.input(&event);
                assert_eq!(o.num(crate::flickable::flickable::CONTENT_Y), tick.saturating_sub(skip) as f64 * 100.);
                o.engine().poll_events();
                assert_eq!(made(), before);
            }
            crate::polish::flush(o.engine());
            assert!(s.row(if custom { 25 } else { 15 }).is_some());
            assert!(made() > before && made() <= before + 5.);
        }
    }

    #[test]
    fn a_burst_of_offsets_builds_only_the_destination_until_queried() {
        macro_rules! example {
            ($kind:literal) => {
                concat!(
                    "import QtQuick\n",
                    $kind,
                    r#"
                {
                    id: list
                    width: 100; height: 60; cacheBuffer: 0; currentIndex: -1; model: 1000
                    property int intermediate: 0
                    delegate: Item {
                        required property int index
                        width: 100; height: 20
                        Component.onCompleted: if (index >= 100 && index < 400) ++list.intermediate
                    }
                }"#
                )
            };
        }
        for qml in [example!("ListView"), example!("GridView")] {
            let o = crate::fixture::create(qml);
            let scene = crate::scene::Scene::new(o.engine());
            scene.set_visibility(2);
            set_parent_item(&o, Some(scene.content()));
            let s = state(&o);
            let pitch = Shape::of(&o).pitch.unwrap_or(20.);
            let at = |i: i32| o.set(crate::flickable::flickable::CONTENT_Y, pitch * i as f64);
            at(200);
            let changed = o.clone();
            o.engine().later(move || {
                changed.set(crate::flickable::flickable::CONTENT_Y, pitch * 300.);
                changed.set(crate::flickable::flickable::CONTENT_Y, pitch * 500.);
            });
            assert!(s.jump_pending.get());
            assert!(s.row(500).is_none());
            o.engine().poll();
            crate::polish::flush(o.engine());
            assert!(s.row(500).is_some());
            assert_eq!(o.get_named("intermediate").unwrap().number(), 0.);
            for i in [200, 300, 700] {
                s.request_position(&o, i, At::Beginning);
            }
            crate::polish::flush(o.engine());
            assert!(s.row(700).is_some());
            assert_eq!(o.get_named("intermediate").unwrap().number(), 0.);
            at(200);
            assert!(s.row_at(&o, Point::new(1., 200. * pitch + 1.)).is_some());
            assert!(o.get_named("intermediate").unwrap().number() > 0.);
        }
    }

    #[test]
    fn stopped_rows_leave_the_scene_before_idle_disposal() {
        let o = crate::fixture::create(
            r#"import QtQuick
            ListView {
                id: list
                width: 100; height: 60; cacheBuffer: 0; currentIndex: -1; model: 1000
                delegate: Item { width: 100; height: 20 }
            }"#,
        );
        let scene = crate::scene::Scene::new(o.engine());
        scene.set_visibility(2);
        set_parent_item(&o, Some(scene.content()));
        let old = state(&o).row(1).unwrap().item.clone();
        o.set(crate::flickable::flickable::CONTENT_Y, 4000.);
        crate::polish::flush(o.engine());
        assert!(old.is_ending());
        assert!(item::parent_item(&old).is_none());
        o.engine().poll();
        assert!(!old.is_destroyed());
        scene.take();
        assert!(!old.is_destroyed());
        for _ in 0..8 {
            o.engine().poll();
        }
        assert!(old.is_destroyed());

        // Losing the scene before the next frame must not strand the
        // stopped rows under a still-live view.
        let stranded = state(&o).row(201).unwrap().item.clone();
        o.set(crate::flickable::flickable::CONTENT_Y, 8000.);
        crate::polish::flush(o.engine());
        assert!(stranded.is_ending());
        set_parent_item(&o, None);
        drop(scene);
        o.engine().poll();
        assert!(stranded.is_destroyed());
    }

    /// The handlers of new rows move the view and change the model while it is being filled.
    #[test]
    fn rows_stay_in_line_whatever_the_handlers_of_new_ones_do() {
        for act in [
            "list.currentIndex = 9",
            "list.contentY += 35",
            "rows.insert(0, { n: 50 })",
            "list.model = rows",
            "rows.clear()",
        ] {
            let code = format!(
                r#"import QtQuick
                GridView {{
                    id: list
                    width: 100; height: 60; cellWidth: 40; cellHeight: 20; cacheBuffer: 0
                    property int times: 3
                    property ListModel source: ListModel {{ id: rows; Component.onCompleted: {{ for (let i = 0; i < 24; i++) append({{ n: i }}) }} }}
                    model: rows
                    delegate: Item {{
                        required property int index
                        required property int n
                        width: 40; height: 20
                        onNChanged: if (n % 2 && list.times-- > 0) {{ {act} }}
                    }}
                }}"#
            );
            let o = crate::fixture::create(code);
            crate::polish::flush(o.engine());
            state(&o).layout(&o);
            let rows = state(&o).rows.borrow();
            let at: Vec<_> = rows.iter().map(|s| (s.index.get().unwrap(), s.pos.get())).collect();
            assert!(at.windows(2).all(|w| w[1].0 == w[0].0 + 1), "{act}: {at:?}");
            let (first, pos) = at.first().copied().unwrap_or_default();
            assert!(at.iter().all(|&(i, y)| y == pos + ((i / 2) as f64 - (first / 2) as f64) * 20.0), "{act}: {at:?}");
        }
    }

    /// A handler can keep its row, which is gone at the next turn as in Qt.
    #[test]
    fn rows_that_ran_something_at_the_end_go_at_the_next_turn() {
        let o = crate::fixture::create(
            r#"import QtQuick
            ListView {
                id: list
                width: 100; height: 60; cacheBuffer: 0; currentIndex: -1; model: 1000
                property int ended: 0
                delegate: Item {
                    width: 100; height: 20
                    Component.onDestruction: ++list.ended
                }
            }"#,
        );
        let scene = crate::scene::Scene::new(o.engine());
        scene.set_visibility(2);
        set_parent_item(&o, Some(scene.content()));
        let old = state(&o).row(1).unwrap().item.clone();
        o.set(crate::flickable::flickable::CONTENT_Y, 4000.);
        crate::polish::flush(o.engine());
        assert!(old.is_ending() && !old.is_destroyed());
        let ended = o.get_named("ended").unwrap().number();
        assert!(ended > 0.);
        o.engine().poll();
        assert!(old.is_destroyed());
        scene.take();
        o.engine().poll();
        assert_eq!(o.get_named("ended").unwrap().number(), ended);
    }

    #[test]
    fn a_jump_drops_a_pending_cache_request_before_it_starts() {
        let o = crate::fixture::create(
            r#"import QtQuick
            ListView {
                id: list
                width: 100; height: 60; cacheBuffer: 60; currentIndex: -1; model: 1000
                property int stale: 0
                delegate: Item {
                    required property int index
                    width: 100; height: 20
                    Component.onCompleted: if(index===4) ++list.stale
                }
            }"#,
        );
        let s = state(&o);
        s.cancel_buffer(&o);
        assert!(s.source().object(4, Mode::Later).is_none());
        s.requested.set(Some((4, 80., true)));
        o.set(view::CACHE, 10.);
        assert!(s.requested.get().is_none());
        o.engine().poll();
        assert_eq!(o.get_named("stale").unwrap().number(), 0.);
        o.set(view::CACHE, 60.);
        s.cancel_buffer(&o);
        assert!(s.source().object(4, Mode::Later).is_none());
        s.requested.set(Some((4, 80., true)));
        o.set(crate::flickable::flickable::CONTENT_Y, 4000.);
        assert!(s.row(200).is_some());
        assert!(s.requested.get().is_none());
        o.engine().poll();
        assert_eq!(o.get_named("stale").unwrap().number(), 0.);
    }

    #[test]
    fn a_row_that_is_being_made_moves_with_the_model_and_goes_with_it() {
        let o = crate::fixture::create(
            r#"import QtQuick
            ListView {
                width: 100; height: 60; cacheBuffer: 60; currentIndex: -1
                model: ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 100; i++) append({ n: i }) } }
                property bool full: true
                onFullChanged: rows.clear()
                onObjectNameChanged: rows.insert(0, { n: -1 })
                delegate: Item { width: 100; height: 20 }
            }"#,
        );
        let s = state(&o);
        s.cancel_buffer(&o);
        assert!(s.source().object(4, Mode::Later).is_none());
        s.requested.set(Some((4, 80., true)));
        o.set(o.ty().slot(dux_engine::Atom::new("objectName")).unwrap(), "one more");
        assert_eq!(s.requested.get().map(|r| r.0), Some(5));
        o.set(o.ty().slot(dux_engine::Atom::new("full")).unwrap(), false);
        assert!(s.requested.get().is_none());
    }

    /// Lists over a DelegateModel, the first with a row 4 that is begun and not ready.
    fn half_made() -> (crate::fixture::Root, Vec<Obj>, Obj) {
        let root = crate::fixture::create(
            r#"import QtQuick
            import QtQml.Models
            Item {
                id: root
                property Item begun: null
                property Item one: a
                property Item two: b
                DelegateModel {
                    id: rows
                    model: 100
                    delegate: Item {
                        id: row
                        required property int index
                        width: 100; height: 20
                        property Item background: panel
                        Item {
                            Rectangle {
                                id: panel
                                parent: a.contentItem
                                y: row.y; width: 100; height: 20; z: -1
                                onParentChanged: if (row.index === 4 && parent === a.contentItem) root.begun = row
                            }
                        }
                        Repeater { model: 250; Item { Item {} } }
                    }
                }
                ListView { id: a; width: 100; height: 60; cacheBuffer: 0; currentIndex: -1; model: rows }
                ListView { id: b; width: 100; height: 40; cacheBuffer: 0; currentIndex: -1; model: rows }
            }"#,
        );
        let lists: Vec<Obj> = ["one", "two"].map(|name| root.get_named(name).unwrap().as_object().unwrap()).into();
        // The model was ready after them.
        lists.iter().for_each(polish::run);
        lists[0].set(view::CACHE, 60.);
        let begun = || root.get_named("begun").and_then(|v| v.as_object());
        for _ in 0..2000 {
            root.engine().poll_events();
            root.engine().incubate_until(Instant::now() + Duration::from_micros(80));
            if begun().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let row = begun().expect("a row made ahead");
        (root, lists, row)
    }

    #[test]
    fn a_background_parented_to_the_view_waits_for_its_row() {
        let (_root, lists, row) = half_made();
        let o = &lists[0];
        let panel = row.get_named("background").unwrap().as_object().unwrap();
        let drawn = || {
            let paint = item::tree(&panel);
            item::tree(&content(o))
                .cmds
                .iter()
                .any(|cmd| matches!(cmd, dux_scene::Cmd::Child { list, .. } if Rc::ptr_eq(list, &paint)))
        };
        assert_eq!(item::parent_item(&panel), Some(content(o)));
        assert!(panel.flag(item::item::VISIBLE));
        assert!(!drawn());
        o.set(crate::flickable::flickable::CONTENT_Y, 40.);
        polish::run(o);
        assert_eq!(panel.num(item::item::Y), 80.);
        assert!(drawn());
    }

    #[test]
    fn a_row_nobody_waits_for_any_more_stays_hidden() {
        let (_root, lists, row) = half_made();
        let panel = row.get_named("background").unwrap().as_object().unwrap();
        let hidden = || (item::state(&row).hidden.get(), item::state(&panel).hidden.get());
        assert_eq!(hidden(), (1, 1));
        item::set_parent_item(&panel, Some(&row));
        item::set_parent_item(&panel, Some(&content(&lists[0])));
        // The model goes on making it.
        lists[0].set(view::CACHE, 0.);
        polish::run(&lists[0]);
        assert!(state(&lists[0]).requested.get().is_none() && !row.is_destroyed());
        assert_eq!(hidden(), (1, 1));
        lists[1].set(crate::flickable::flickable::CONTENT_Y, 60.);
        polish::run(&lists[1]);
        assert_eq!(hidden(), (0, 0));
        assert_eq!(row.num(item::item::Y), 80.);
    }

    #[test]
    fn a_row_made_ahead_shows_once_it_has_its_place() {
        let (_root, lists, row) = half_made();
        let o = &lists[0];
        let s = state(o);
        let hidden = |i: &Obj| item::state(i).hidden.get() > 0;
        assert!(s.row(4).is_none() && hidden(&row));
        assert!(row.flag(item::item::VISIBLE), "as Qt's, which culls it");
        // Scrolled to before it is ready.
        o.set(crate::flickable::flickable::CONTENT_Y, 40.);
        polish::run(o);
        assert_eq!(s.row(4).unwrap().item, row);
        assert!(!hidden(&row));
        assert_eq!(row.num(item::item::Y), 80.);
    }

    #[test]
    fn a_frame_makes_only_the_rows_in_sight_of_a_view_that_was_empty() {
        let fill = || {
            let o = crate::fixture::create(
                r#"import QtQuick
                ListView {
                    width: 100; height: 100; cacheBuffer: 80
                    model: ListModel { id: rows }
                    delegate: Item { width: 100; height: 20 }
                    function fill() { for (let i = 0; i < 50; i++) rows.append({ n: i }) }
                }"#,
            );
            o.engine().invoke(&o, "fill", &[]).unwrap().unwrap();
            o
        };
        let made = |o: &Obj| state(o).rows.borrow().len();
        let o = fill();
        polish::run(&o);
        assert_eq!(made(&o), 6);
        assert_eq!(state(&o).count.get(), 50);
        let forced = fill();
        forced.engine().invoke(&forced, "forceLayout", &[]).unwrap().unwrap();
        assert_eq!(made(&forced), 10);
    }
}
