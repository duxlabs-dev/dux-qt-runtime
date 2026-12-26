//! `Row`, `Column`, `Grid` and `Flow`: they place their children, by the maths of [`crate::positioner`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, class};
use dux_scene::{Insets, Point, Size};

use crate::item::{self, Change, ITEM, Visual, has_height, has_width, set_implicit_size, unwatch, wants_visible};
use crate::polish;
use crate::positioner::{Child, Kind as Shape, Positioner, Scratch, Transition};
use crate::repeater::REPEATER;
use crate::view_transition as transition;

class! {
    /// What the four have in common.
    pub BASE "QQuickBasePositioner": ITEM, mod base {
        kind: Kind::Abstract("Positioner is an abstract type that is only available as an attached property.");
        state: |_| Rc::new(State::default());
        attached: POSITIONER;
        fixed: ["implicitWidth", "implicitHeight"];
        props {
            SPACING "spacing": Ty::Real;
            POPULATE "populate": Ty::Object("Transition");
            MOVE "move": Ty::Object("Transition");
            ADD "add": Ty::Object("Transition");
            PADDING "padding": Ty::Real, flag::RESET;
            TOP "topPadding": Ty::Real, flag::RESET;
            LEFT "leftPadding": Ty::Real, flag::RESET;
            RIGHT "rightPadding": Ty::Real, flag::RESET;
            BOTTOM "bottomPadding": Ty::Real, flag::RESET;
        }
        signals { COMPLETE "positioningComplete"; }
        methods { "forceLayout" => |o, _| { if state(o).dirty.get() { arrange(o) } Ok(Value::Undefined) }; }
    }
}

class! {
    pub ROW "Row": BASE, mod row {
        tells: true;
        props {
            DIRECTION "layoutDirection": Ty::Enum("LayoutDirection");
            EFFECTIVE "effectiveLayoutDirection": Ty::Enum("LayoutDirection"), flag::READONLY;
        }
    }
}

class! {
    pub COLUMN "Column": BASE, mod column {}
}

class! {
    pub GRID "Grid": BASE, mod grid {
        tells: true;
        props {
            ROWS "rows": Ty::Int => Def::Num(-1.0);
            COLUMNS "columns": Ty::Int => Def::Num(-1.0);
            ROW_SPACING "rowSpacing": Ty::Real, flag::RESET => Def::Num(-1.0);
            COLUMN_SPACING "columnSpacing": Ty::Real, flag::RESET => Def::Num(-1.0);
            FLOW "flow": Ty::Enum("Flow");
            DIRECTION "layoutDirection": Ty::Enum("LayoutDirection");
            EFFECTIVE "effectiveLayoutDirection": Ty::Enum("LayoutDirection"), flag::READONLY;
            H_ALIGN "horizontalItemAlignment": Ty::Enum("HAlignment") => Def::Num(1.0);
            EFFECTIVE_H_ALIGN "effectiveHorizontalItemAlignment": Ty::Enum("HAlignment"), flag::READONLY
                => Def::Num(1.0);
            V_ALIGN "verticalItemAlignment": Ty::Enum("VAlignment") => Def::Num(32.0);
        }
        notify {
            "horizontalAlignmentChanged" => "horizontalItemAlignment";
            "effectiveHorizontalAlignmentChanged" => "effectiveHorizontalItemAlignment";
            "verticalAlignmentChanged" => "verticalItemAlignment";
        }
        enums {
            "Flow" { LeftToRight = 0, TopToBottom = 1 }
            "HAlignment" { AlignLeft = 1, AlignRight = 2, AlignHCenter = 4 }
            "VAlignment" { AlignTop = 32, AlignBottom = 64, AlignVCenter = 128 }
        }
    }
}

class! {
    pub FLOW "Flow": BASE, mod flow {
        tells: true;
        props {
            FLOW "flow": Ty::Enum("Flow");
            DIRECTION "layoutDirection": Ty::Enum("LayoutDirection");
            EFFECTIVE "effectiveLayoutDirection": Ty::Enum("LayoutDirection"), flag::READONLY;
        }
        enums { "Flow" { LeftToRight = 0, TopToBottom = 1 } }
    }
}

class! {
    /// What a positioned item can ask about its place.
    pub POSITIONER "QQuickPositionerAttached": dux_engine::builtin::QT_OBJECT, mod positioner {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Place::default());
        attached: POSITIONER;
        props {
            INDEX "index": Ty::Int, flag::READONLY | flag::COMPUTED;
            FIRST "isFirstItem": Ty::Bool, flag::READONLY | flag::COMPUTED;
            LAST "isLastItem": Ty::Bool, flag::READONLY | flag::COMPUTED;
        }
    }
}

const SIDES: [Slot; 4] = [base::TOP, base::LEFT, base::RIGHT, base::BOTTOM];

#[derive(Default)]
struct State {
    children: RefCell<Vec<Placed>>,
    /// Of `SIDES`, those with a padding of their own.
    own: Cell<[bool; 4]>,
    /// `padding` is being given to the other sides.
    spreading: Cell<bool>,
    /// A child has anchors that are the positioner's to decide. It stays out of it from then on, as in Qt.
    conflict: Cell<bool>,
    arranged: Cell<bool>,
    dirty: Cell<bool>,
    scratch: RefCell<Scratch>,
}

struct Placed {
    item: WeakObj,
    watch: u64,
    child: Child,
    /// The padding in the item's position on the axis the positioner leaves to it.
    padded: Point,
    /// Where a transition takes the item.
    target: Rc<Cell<Option<Point>>>,
    /// It has no width or no height. What it draws outside of that is not shown either.
    hidden: bool,
}

impl Placed {
    fn hide(&mut self, on: bool) {
        if std::mem::replace(&mut self.hidden, on) != on
            && let Some(item) = self.item.upgrade().filter(|i| !i.is_destroyed())
        {
            item::hide(&item, on);
        }
    }

    fn leave(mut self) {
        self.hide(false);
        if let Some(c) = self.item.upgrade() {
            unwatch(&c, self.watch);
        }
    }
}

fn state(o: &Obj) -> &State {
    o.state().expect("a positioner has its state")
}

struct Laid;

impl Visual for Laid {
    fn polish(&self, o: &Obj) {
        // `forceLayout` may have been first.
        if state(o).dirty.get() {
            arrange(o);
        }
    }
}

fn shape(o: &Obj) -> Shape {
    let c = o.ty().class;
    match () {
        () if c.is(&ROW) => Shape::Row,
        () if c.is(&COLUMN) => Shape::Column,
        () if c.is(&GRID) => Shape::Grid,
        () => Shape::Flow,
    }
}

fn rules(o: &Obj) -> Positioner {
    let kind = shape(o);
    let direction = match kind {
        Shape::Row => Some(row::EFFECTIVE),
        Shape::Grid => Some(grid::EFFECTIVE),
        Shape::Flow => Some(flow::EFFECTIVE),
        Shape::Column => None,
    };
    let rtl = direction.is_some_and(|s| o.num(s) == 1.0);
    let at_least = |slot: Slot| Some(o.num(slot)).filter(|n| *n >= 0.0);
    let mut p = Positioner {
        kind,
        spacing: o.num(base::SPACING),
        padding: Insets {
            left: o.num(base::LEFT),
            top: o.num(base::TOP),
            right: o.num(base::RIGHT),
            bottom: o.num(base::BOTTOM),
        },
        rtl,
        width: has_width(o).then(|| o.num(item::item::WIDTH)),
        height: has_height(o).then(|| o.num(item::item::HEIGHT)),
        ..Default::default()
    };
    if kind == Shape::Flow {
        p.top_to_bottom = o.num(flow::FLOW) == 1.0;
    }
    if kind == Shape::Grid {
        p.top_to_bottom = o.num(grid::FLOW) == 1.0;
        p.columns = at_least(grid::COLUMNS).unwrap_or(0.0) as usize;
        p.rows = at_least(grid::ROWS).unwrap_or(0.0) as usize;
        p.column_spacing = at_least(grid::COLUMN_SPACING);
        p.row_spacing = at_least(grid::ROW_SPACING);
        let part = |n: f64, end: f64, center: f64| if n == end { 1.0 } else { f64::from(u8::from(n == center)) / 2.0 };
        let x = part(o.num(grid::EFFECTIVE_H_ALIGN), 2.0, 4.0);
        // The whole is mirrored after the items are aligned.
        p.alignment = Point::new(if rtl { 1.0 - x } else { x }, part(o.num(grid::V_ALIGN), 64.0, 128.0));
    }
    p
}

pub(crate) fn child_changed(me: &WeakObj, c: &Obj, change: Change) {
    let resized = match change {
        Change::Geometry(old) => old.w != c.num(item::item::WIDTH) || old.h != c.num(item::item::HEIGHT),
        Change::Visible | Change::Order => true,
        _ => false,
    };
    if resized && let Some(o) = me.upgrade() {
        dirty(&o);
    }
}

/// Takes in children that came, went or moved.
fn refresh(o: &Obj, padding: Insets, kind: Shape) {
    let s = state(o);
    let mut old = s.children.take();
    let mut now = Vec::with_capacity(old.len());
    for c in item::children(o).into_iter().filter(|c| !c.is_class(&REPEATER)) {
        let known = old.iter().position(|p| p.item.is(&c)).map(|i| old.swap_remove(i));
        let mut p = known.unwrap_or_else(|| {
            let watch = item::observe(&c, item::Watch::Placed(o.downgrade()));
            Placed {
                item: c.downgrade(),
                watch,
                child: Child::new(Size::default()),
                padded: Point::default(),
                target: Rc::default(),
                hidden: false,
            }
        });
        let g = item::geometry(&c);
        p.hide(g.w == 0. || g.h == 0.);
        p.child.size = Size::new(g.w, g.h);
        p.child.visible = wants_visible(&c);
        let at = p.target.get().unwrap_or(Point::new(g.x, g.y));
        p.child.position = at;
        p.child.offset = Point::new(at.x - p.padded.x, at.y - p.padded.y);
        if p.child.included() {
            p.padded = match kind {
                Shape::Row => Point::new(0.0, padding.top),
                Shape::Column => Point::new(padding.left, 0.0),
                _ => Point::default(),
            };
        }
        now.push(p);
    }
    old.into_iter().for_each(Placed::leave);
    *s.children.borrow_mut() = now;
}

fn conflicts(o: &Obj, kind: Shape) -> bool {
    use crate::anchor_lines::{BOTH, HORIZONTAL, VERTICAL, anchored_along};
    let s = state(o);
    if s.conflict.get() {
        return true;
    }
    let (name, axes, which) = match kind {
        Shape::Row => ("Row", HORIZONTAL, "left, right, horizontalCenter, fill or centerIn anchors"),
        Shape::Column => ("Column", VERTICAL, "top, bottom, verticalCenter, fill or centerIn anchors"),
        Shape::Grid => ("Grid", BOTH, "anchors"),
        Shape::Flow => ("Flow", BOTH, "anchors"),
    };
    let children = s.children.borrow();
    let mut placed = children.iter().filter(|p| p.child.included()).filter_map(|p| p.item.upgrade());
    if !placed.any(|c| anchored_along(&c, axes)) {
        return false;
    }
    drop(placed);
    drop(children);
    s.conflict.set(true);
    o.warn(&format!("Cannot specify {which} for items inside {name}. {name} will not function."));
    true
}

/// Places the children now.
pub fn arrange(o: &Obj) {
    if o.is_destroyed() {
        return;
    }
    let s = state(o);
    s.dirty.set(false);
    let rules = rules(o);
    refresh(o, rules.padding, rules.kind);
    if conflicts(o, rules.kind) {
        return;
    }
    let mut all: Vec<Child> = s.children.borrow().iter().map(|p| p.child).collect();
    if rules.columns > 0 && rules.rows > 0 {
        let (count, room) = (all.iter().filter(|c| c.included()).count(), rules.columns.saturating_mul(rules.rows));
        if count > room {
            o.warn(&format!("Grid contains more visible items ({count}) than rows*columns ({room})"));
        }
    }
    let size = rules.arrange(&mut all, !s.arranged.replace(true), &mut s.scratch.borrow_mut());
    let mut places = Vec::with_capacity(all.len());
    for (p, c) in s.children.borrow_mut().iter_mut().zip(&all) {
        p.child = *c;
        places.push((p.item.clone(), *c, p.target.clone()));
    }
    set_implicit_size(o, size.w, size.h);
    let last = all.iter().filter_map(|c| c.index).max();
    // What the transitions of all are about: the items that are new.
    let new = |c: &Child| c.index.filter(|_| matches!(c.transition, Transition::Populate | Transition::Add));
    let targets: Vec<_> = places.iter().filter_map(|(w, c, _)| Some((new(c)? as i32, w.upgrade()?))).collect();
    for (w, c, target) in places {
        let Some(i) = w.upgrade() else { continue };
        if let Some(index) = c.index {
            let mut c = c;
            // The other axis is the item's own, which may have moved there with the size set above.
            let at = target.get().unwrap_or_else(|| {
                let g = item::geometry(&i);
                Point::new(g.x, g.y)
            });
            match rules.kind {
                Shape::Row if at.y != c.previous.y => c.position.y += at.y - c.previous.y,
                Shape::Column if at.x != c.previous.x => c.position.x += at.x - c.previous.x,
                _ => {}
            }
            place(o, &i, index as i32, &c, &target, &targets);
        }
        if let Some(a) = i.attached_if(&POSITIONER) {
            place_of(&a).tell(&a, (c.index, last));
        }
    }
    o.emit(base::COMPLETE, &[]);
}

/// Puts an item where it belongs, in a transition when there is one for why it goes there.
fn place(o: &Obj, i: &Obj, index: i32, c: &Child, target: &Rc<Cell<Option<Point>>>, all: &[(i32, Obj)]) {
    let slot = match c.transition {
        Transition::None => return,
        Transition::Populate => base::POPULATE,
        Transition::Add => base::ADD,
        Transition::Move => base::MOVE,
    };
    let Some(t) = o.obj(slot).filter(|t| t.flag(transition::transition::ENABLED)) else {
        if target.take().is_some() {
            transition::cancel(i);
        }
        item::set_position(i, c.position);
        return;
    };
    target.set(Some(c.position));
    let done = target.clone();
    transition::run(&t, i, index, c.position, all, move || done.set(None));
}

/// Where an item is among those placed, and where the last one is.
#[derive(Default)]
struct Place(Cell<Option<(Option<usize>, Option<usize>)>>);

fn place_of(a: &Obj) -> &Place {
    a.state().expect("the attached object has its state")
}

impl Place {
    fn tell(&self, a: &Obj, now: (Option<usize>, Option<usize>)) {
        let old = self.0.replace(Some(now));
        if old != Some(now) {
            [positioner::INDEX, positioner::FIRST, positioner::LAST].into_iter().for_each(|s| a.announce(s));
        }
    }

    fn find(a: &Obj) -> Option<(Option<usize>, Option<usize>)> {
        let item = a.parent()?;
        let p = item::parent_item(&item).filter(|p| p.is_class(&BASE))?;
        let all = state(&p).children.borrow();
        let index = all.iter().find(|c| c.item.is(&item))?.child.index;
        Some((index, all.iter().filter_map(|c| c.child.index).max()))
    }
}

impl Native for Place {
    dux_engine::renew!();

    fn read(&self, a: &Obj, slot: Slot) -> Value {
        let (index, last) = self.0.get().or_else(|| Self::find(a)).unwrap_or_default();
        match slot {
            positioner::INDEX => index.map_or(Value::Number(-1.0), Value::from),
            positioner::FIRST => Value::Bool(index == Some(0)),
            _ => Value::Bool(index.is_some() && index == last),
        }
    }
}

/// A delegate can ask to be revealed before the next frame. Position its
/// row and enclosing sections in order, leaving other columns queued.
pub(crate) fn prepare_delegate(root: &Obj) {
    let mut parent = item::parent_item(root);
    while let Some(o) = parent {
        if o.is_class(&BASE) && polish::is_requested(&o) {
            polish::ensure(&o);
        }
        parent = item::parent_item(&o);
    }
}

/// Something changed that the places depend on.
pub(crate) fn dirty(o: &Obj) {
    if o.is_complete() {
        state(o).dirty.set(true);
        polish::request(o);
    }
}

// The explicit direction belongs to QML. Mirroring reverses the effective
// direction without changing the explicit one, including on reparenting.
fn update_direction(o: &Obj, kind: Shape) -> Option<Slot> {
    let (direction, effective) = match kind {
        Shape::Row => (row::DIRECTION, row::EFFECTIVE),
        Shape::Grid => (grid::DIRECTION, grid::EFFECTIVE),
        Shape::Flow => (flow::DIRECTION, flow::EFFECTIVE),
        Shape::Column => return None,
    };
    let rtl = (o.num(direction) == 1.) != crate::attached::mirrored(o);
    if kind == Shape::Grid {
        let align = o.num(grid::H_ALIGN);
        let flip = rtl && matches!(align, 1. | 2.);
        o.set_quiet(grid::EFFECTIVE_H_ALIGN, if flip { 3. - align } else { align });
    }
    if (o.num(effective) == 1.) == rtl {
        return None;
    }
    o.set_quiet(effective, f64::from(u8::from(rtl)));
    Some(effective)
}

pub(crate) fn mirror_changed(o: &Obj) {
    if o.is_class(&BASE)
        && let Some(slot) = update_direction(o, shape(o))
        && o.is_complete()
    {
        arrange(o);
        o.announce(slot);
        if o.is_class(&GRID) {
            o.announce(grid::EFFECTIVE_H_ALIGN);
        }
    }
}

impl Native for State {
    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Laid);
        item::observe(o, item::Watch::Children);
    }

    fn filter(&self, _: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if let Some(i) = SIDES.iter().position(|s| *s == slot)
            && !self.spreading.get()
        {
            item::set_own(&self.own, i, true);
        }
        Some(value)
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        // As wide as its items again, it may still have the lines of the width it had.
        if matches!(slot, item::item::WIDTH | item::item::HEIGHT) && o.is_complete() {
            dirty(o)
        }
        let Some(i) = SIDES.iter().position(|s| *s == slot) else { return false };
        item::set_own(&self.own, i, false);
        self.spreading.set(true);
        o.set(slot, o.num(base::PADDING));
        self.spreading.set(false);
        true
    }

    fn announced(&self, o: &Obj, slot: Slot) {
        match (shape(o), slot) {
            (Shape::Row, row::DIRECTION) => o.announce(row::EFFECTIVE),
            (Shape::Flow, flow::DIRECTION) => o.announce(flow::EFFECTIVE),
            (Shape::Grid, grid::DIRECTION) => {
                o.announce(grid::EFFECTIVE);
                o.announce(grid::EFFECTIVE_H_ALIGN);
            }
            (Shape::Grid, grid::H_ALIGN) => o.announce(grid::EFFECTIVE_H_ALIGN),
            _ => {}
        }
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == base::PADDING {
            self.spreading.set(true);
            let own = self.own.get();
            for (s, _) in SIDES.iter().zip(own).filter(|(_, own)| !own) {
                o.set(*s, o.num(slot));
            }
            self.spreading.set(false);
        }
        let kind = shape(o);
        // A direction handler already sees the new effective values. Their signals follow it.
        if matches!(
            (kind, slot),
            (Shape::Row, row::DIRECTION)
                | (Shape::Flow, flow::DIRECTION)
                | (Shape::Grid, grid::DIRECTION | grid::H_ALIGN)
        ) {
            update_direction(o, kind);
        }
        // What says how the items run counts at once, the sizes and spaces with the next frame.
        let turned = match kind {
            Shape::Row => slot == row::DIRECTION,
            Shape::Column => false,
            Shape::Flow => matches!(slot, flow::FLOW | flow::DIRECTION),
            Shape::Grid => match slot {
                grid::ROW_SPACING | grid::COLUMN_SPACING => o.num(slot) >= 0.0,
                grid::COLUMNS | grid::ROWS | grid::FLOW => true,
                grid::DIRECTION | grid::H_ALIGN | grid::V_ALIGN => true,
                _ => false,
            },
        };
        if turned && o.is_complete() {
            arrange(o);
            return;
        }
        // The size is nothing to those that begin at the left.
        let sized = matches!(slot, item::item::WIDTH | item::item::HEIGHT)
            && (has_width(o) || has_height(o))
            && (shape(o) == Shape::Flow || rules(o).rtl);
        if sized || (base::SPACING..o.ty().class.slot_count()).contains(&slot) {
            dirty(o);
        }
    }

    fn complete(&self, o: &Obj) {
        update_direction(o, shape(o));
        arrange(o);
    }

    fn destroyed(&self, _: &Obj) {
        self.children.take().into_iter().for_each(Placed::leave);
    }
}

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[("Row", &ROW), ("Column", &COLUMN), ("Grid", &GRID), ("Flow", &FLOW), ("Positioner", &BASE)],
    );
}

/// As on Qt, also for what the child draws and takes presses with outside of itself.
#[test]
fn a_child_without_a_size_is_not_there() {
    use dux_scene::{Button, InputEvent, Modifiers, Size};

    let cases = [
        ("Column", "height", "width"),
        ("Row", "width", "height"),
        ("Flow", "height", "width"),
        ("Grid", "width", "height"),
    ];
    for (kind, side, across) in cases {
        let source = format!(
            r#"import QtQuick
            Window {{
                id: win
                property int hits
                property alias kid: kid
                property alias other: other
                {kind} {{
                    Item {{
                        id: kid
                        {side}: other.width
                        {across}: 50
                        MouseArea {{ width: 90; height: 90; onPressed: win.hits++ }}
                    }}
                }}
                Item {{ id: other }}
            }}"#
        );
        let w = crate::fixture::create(source);
        let scene = crate::window::scene_of(&w).unwrap();
        scene.set_size(Size::new(200., 200.));
        let mut time_ms = 0;
        let mut press = || {
            scene.advance(std::time::Instant::now());
            let before = w.get_named("hits").unwrap().number();
            let (pos, button, modifiers) = (Point::new(25., 25.), Button::LEFT, Modifiers(0));
            time_ms += 1000;
            scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
            scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms: time_ms + 1 });
            w.get_named("hits").unwrap().number() > before
        };
        let [kid, other] = ["kid", "other"].map(|name| w.get_named(name).unwrap().as_object().unwrap());
        assert!(!press(), "{kind}");
        other.set(item::item::WIDTH, 50.);
        assert!(press(), "{kind}");
        other.set(item::item::WIDTH, 0.);
        assert!(!press() && kid.flag(item::item::VISIBLE), "{kind}");
        item::set_parent_item(&kid, Some(&other));
        assert!(press(), "{kind}");
    }
}
