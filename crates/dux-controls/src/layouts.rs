//! Layouts share the track solver with the headless geometry tests.
mod flex;
mod proxy;
use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, class};
use dux_quick::{
    anchor_lines,
    item::{self, Change, ITEM, item as i},
    layout::{Align, Axis, Hints, Item, Kind as Mode, Layout, Scratch},
};
use dux_scene::{Insets, Size};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub fn register(e: &Engine) {
    e.register(
        "QtQuick.Layouts",
        &[],
        &[
            ("Layout", &LAYOUT),
            ("FlexboxLayout", &flex::FLEX),
            ("LayoutItemProxy", &proxy::PROXY),
            ("RowLayout", &ROW),
            ("ColumnLayout", &COLUMN),
            ("GridLayout", &GRID),
            ("StackLayout", &STACK),
        ],
    );
}

class! {
    pub LAYOUT "Layout", mod layout {
        kind: Kind::Abstract("Layout is an attached type");
        attached: ATTACHED;
        enums {
            "SizePolicy" { SizePolicyImplicit = 1, SizePolicyExplicit = 2 }
        }
    }
}

class! {
    pub ATTACHED "LayoutAttached", mod a {
        state: |_| Rc::new(Attached::default());
        props {
            MIN_W "minimumWidth": Ty::Real, flag::RESET;
            MIN_H "minimumHeight": Ty::Real, flag::RESET;
            PREF_W "preferredWidth": Ty::Real => Def::Num(-1.);
            PREF_H "preferredHeight": Ty::Real => Def::Num(-1.);
            MAX_W "maximumWidth": Ty::Real, flag::RESET => Def::Num(f64::INFINITY);
            MAX_H "maximumHeight": Ty::Real, flag::RESET => Def::Num(f64::INFINITY);
            FILL_W "fillWidth": Ty::Bool;
            FILL_H "fillHeight": Ty::Bool;
            ROW "row": Ty::Int;
            COLUMN "column": Ty::Int;
            ROW_SPAN "rowSpan": Ty::Int => Def::Num(1.);
            COLUMN_SPAN "columnSpan": Ty::Int => Def::Num(1.);
            ALIGN "alignment": Ty::Int;
            MARGINS "margins": Ty::Real;
            LEFT "leftMargin": Ty::Real, flag::RESET;
            TOP "topMargin": Ty::Real, flag::RESET;
            RIGHT "rightMargin": Ty::Real, flag::RESET;
            BOTTOM "bottomMargin": Ty::Real, flag::RESET;
            STRETCH_W "horizontalStretchFactor": Ty::Int => Def::Num(-1.);
            STRETCH_H "verticalStretchFactor": Ty::Int => Def::Num(-1.);
            POLICY "useDefaultSizePolicy": Ty::Enum("SizePolicy") => Def::Num(2.);
        }
    }
}

class! {
    LINEAR "LinearLayout": ITEM, mod linear {
        props {
            SPACING "spacing": Ty::Real => Def::Num(5.);
            DIRECTION "layoutDirection": Ty::Int;
            UNIFORM "uniformCellSizes": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub ROW "RowLayout": LINEAR, mod row {
        state: |_| State::new(Mode::Row);
        tells: true;
    }
}

class! {
    pub COLUMN "ColumnLayout": LINEAR, mod column {
        state: |_| State::new(Mode::Column);
        tells: true;
    }
}

class! {
    pub GRID "GridLayout": ITEM, mod grid {
        state: |_| State::new(Mode::Grid);
        tells: true;
        props {
            COLUMNS "columns": Ty::Int => Def::Num(-1.);
            ROWS "rows": Ty::Int => Def::Num(-1.);
            X_SPACE "columnSpacing": Ty::Real => Def::Num(5.);
            Y_SPACE "rowSpacing": Ty::Real => Def::Num(5.);
            FLOW "flow": Ty::Enum("Flow");
            DIRECTION "layoutDirection": Ty::Int;
            UNIFORM_X "uniformCellWidths": Ty::Bool, flag::FINAL;
            UNIFORM_Y "uniformCellHeights": Ty::Bool, flag::FINAL;
        }
        enums {
            "Flow" { LeftToRight = 0, TopToBottom = 1 }
        }
    }
}

class! {
    pub STACK "StackLayout": ITEM, mod stack {
        state: |_| State::new(Mode::Stack);
        attached: STACK_ATTACHED;
        tells: true;
        props {
            COUNT "count": Ty::Int, flag::READONLY;
            CURRENT "currentIndex": Ty::Int => Def::Num(-1.);
        }
        methods {
            "itemAt(int)" => |o,a| {
                let index=crate::number(a,0);
                Ok(Value::object(if index<0. {None}else{pages(o).into_iter().nth(index as usize)}))
            };
        }
    }
}

class! {
    STACK_ATTACHED "StackLayoutAttached", mod page {
        props {
            INDEX "index": Ty::Int, flag::READONLY => Def::Num(-1.);
            CURRENT "isCurrentItem": Ty::Bool, flag::READONLY;
            LAYOUT "layout": Ty::Object("StackLayout"), flag::READONLY;
        }
    }
}

#[derive(Default)]
struct Attached {
    explicit: Cell<u32>,
    inherited: Cell<Option<Slot>>,
    /// The width and height that stand for the implicit ones of an item without them: those before a layout set them.
    own: [Cell<Option<f64>>; 2],
}
impl Attached {
    fn has(&self, s: Slot) -> bool {
        self.explicit.get() & (1 << s) != 0
    }
    fn inherit(&self, o: &Obj, s: Slot, v: impl Into<Value>) {
        if !self.has(s) {
            self.inherited.set(Some(s));
            o.set(s, v);
            self.inherited.set(None)
        }
    }
    fn invalidate(&self, o: &Obj) {
        if let Some(parent) = o.parent().filter(item::is_item).and_then(|c| item::parent_item(&c))
            && parent.state::<State>().is_some()
        {
            request(&parent)
        }
    }
}
impl Native for Attached {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        let inherited = self.inherited.take() == Some(s);
        // One below nothing stands for none.
        if !inherited && matches!(s, a::MIN_W | a::MIN_H | a::MAX_W | a::MAX_H) && v.as_number().is_some_and(|n| n < 0.)
        {
            self.reset(o, s);
            return None;
        }
        if !inherited && !self.has(s) {
            self.explicit.set(self.explicit.get() | (1 << s));
            self.invalidate(o)
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        self.explicit.set(self.explicit.get() & !(1 << s));
        let hints = o.parent().and_then(|p| p.state::<State>().map(|s| s.hints.get()));
        let v = match s {
            a::LEFT..=a::BOTTOM => o.get(a::MARGINS),
            a::MIN_W => hints.map_or(0., |h| h.minimum.w).into(),
            a::MIN_H => hints.map_or(0., |h| h.minimum.h).into(),
            a::MAX_W => hints.map_or(f64::INFINITY, |h| h.maximum.w).into(),
            a::MAX_H => hints.map_or(f64::INFINITY, |h| h.maximum.h).into(),
            _ => 0f64.into(),
        };
        self.inherit(o, s, v);
        self.invalidate(o);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == a::MARGINS {
            for slot in a::LEFT..=a::BOTTOM {
                self.inherit(o, slot, o.num(s))
            }
        }
        self.invalidate(o)
    }
}
/// The size of a layout whose children have no places yet.
const UNPLACED: Size = Size::new(f64::NAN, f64::NAN);
struct State {
    kind: Mode,
    busy: Cell<bool>,
    watches: RefCell<Vec<(WeakObj, u64)>>,
    scratch: RefCell<Scratch>,
    inputs: RefCell<Vec<Item>>,
    hints: Cell<Hints>,
    /// The size its children were last placed for.
    placed: Cell<Size>,
    /// Somebody else has placed a child since.
    moved: Cell<bool>,
    /// Which of its children it counted when something in it had last changed.
    counted: RefCell<Vec<bool>>,
    /// It waits to be laid out, and another size doesn't hurry that.
    stale: Cell<bool>,
    complaints: RefCell<Vec<(usize, String)>>,
    /// A stack has other pages than when it was last laid out.
    turned: Cell<bool>,
    /// The program has given the stack an index, which it keeps when its last page goes.
    chosen: Cell<bool>,
}
impl State {
    fn new(kind: Mode) -> Rc<Self> {
        Rc::new(Self {
            kind,
            busy: Cell::default(),
            watches: RefCell::default(),
            scratch: RefCell::default(),
            inputs: RefCell::default(),
            hints: Cell::default(),
            placed: Cell::default(),
            moved: Cell::default(),
            counted: RefCell::default(),
            stale: Cell::default(),
            complaints: RefCell::default(),
            turned: Cell::default(),
            chosen: Cell::default(),
        })
    }
    fn clear(&self) {
        item::unwatch_all(self.watches.take());
    }
    /// Whether they are others than before.
    fn watch(&self, o: &Obj, children: &[Obj]) -> bool {
        if self.watches.borrow().iter().map(|(w, _)| w).zip(children).all(|(w, c)| w.is(c))
            && self.watches.borrow().len() == children.len()
        {
            return false;
        }
        self.clear();
        for c in children {
            let weak = o.downgrade();
            let id = item::watch(c, move |_, change| {
                if let Change::Geometry(_) = change {
                    if let Some(o) = weak.upgrade() {
                        let state = o.state::<State>().unwrap();
                        state.moved.set(state.moved.get() || !state.busy.get())
                    }
                } else if matches!(
                    change,
                    Change::Visible
                        | Change::ImplicitWidth
                        | Change::ImplicitHeight
                        | Change::Baseline
                        | Change::Order
                        | Change::Parent
                        | Change::Destroyed
                ) && let Some(o) = weak.upgrade()
                    // One that is out of sight along with its layout keeps its place there.
                    && (change != Change::Visible || o.flag(i::VISIBLE))
                {
                    if change == Change::Order {
                        follow(&o)
                    }
                    request(&o)
                }
            });
            self.watches.borrow_mut().push((c.downgrade(), id));
        }
        true
    }
    fn settings(&self, o: &Obj) -> Layout {
        let mut l = Layout { kind: self.kind, ..Default::default() };
        match self.kind {
            Mode::Grid => {
                let limit = |n: f64| if n < 0. { usize::MAX } else { n as usize };
                l.columns = limit(o.num(grid::COLUMNS));
                l.rows = limit(o.num(grid::ROWS));
                l.top_to_bottom = o.num(grid::FLOW) == 1.;
                l.rtl = o.num(grid::DIRECTION) == 1.;
                l.uniform_widths = o.flag(grid::UNIFORM_X);
                l.uniform_heights = o.flag(grid::UNIFORM_Y);
                l.column_spacing = o.num(grid::X_SPACE);
                l.row_spacing = o.num(grid::Y_SPACE);
            }
            Mode::Stack => {
                l.current_index = if o.num(stack::CURRENT) < 0. { usize::MAX } else { o.num(stack::CURRENT) as usize }
            }
            _ => {
                l.rtl = o.num(linear::DIRECTION) == 1.;
                l.uniform_widths = o.flag(linear::UNIFORM) && self.kind == Mode::Row;
                l.uniform_heights = o.flag(linear::UNIFORM) && self.kind == Mode::Column;
                l.column_spacing = o.num(linear::SPACING);
                l.row_spacing = l.column_spacing;
            }
        }
        l.rtl ^= dux_quick::attached::mirrored(o);
        l
    }
}
#[derive(PartialEq)]
enum Policy {
    Fixed,
    Preferred,
    Expanding,
}

fn size_policy(c: &Obj, vertical: bool) -> Policy {
    use crate::{buttons, combo, control, ranges};
    use Policy::*;
    if c.is_class(&ranges::DIAL) || c.is_class(&control::PANE) {
        return Preferred;
    }
    let along = if c.is_class(&ranges::SLIDER) {
        Some(c.flag(ranges::slider::VERTICAL) == vertical)
    } else if c.is_class(&ranges::RANGE) {
        Some(c.flag(ranges::range::VERTICAL) == vertical)
    } else if c.is_class(&ranges::PROGRESS) {
        Some(!vertical)
    } else {
        None
    };
    if let Some(along) = along {
        return if along { Expanding } else { Fixed };
    }
    if !vertical && (c.is_class(&buttons::ABSTRACT) || c.is_class(&combo::COMBO) || c.is_class(&ranges::SPIN)) {
        return Preferred;
    }
    Fixed
}
fn measure(c: &Obj, stacked: bool, visible: bool) -> Item {
    let att = c.attached(&ATTACHED);
    let props = att.state::<Attached>().unwrap();
    let n = |s| att.num(s);
    let nested = c.state::<State>().map(|s| s.hints.get());
    let pages = c.state::<State>().is_some_and(|s| s.kind == Mode::Stack);
    let align = n(a::ALIGN) as u32;
    let axis = |vertical: bool| {
        let j = usize::from(vertical);
        let implicit = match c.num(i::IMPLICIT_WIDTH + j) {
            implicit if implicit > 0. => implicit.ceil(),
            _ => {
                let own = props.own[j].get().unwrap_or_else(|| c.num(i::WIDTH + j));
                // Nobody asks a hidden one yet, but of a stack all are asked.
                if visible || stacked {
                    props.own[j].set(Some(own));
                }
                // A layout never wants more than what is in it can fill.
                match nested.filter(|h| !h.empty) {
                    Some(h) => own.min(if vertical { h.maximum.h } else { h.maximum.w }),
                    None => own,
                }
            }
        };
        let pref = n(a::PREF_W + j);
        let stretch = n(a::STRETCH_W + j);
        let policy = if n(a::POLICY) == 1. { size_policy(c, vertical) } else { Policy::Fixed };
        let fill = if props.has(a::FILL_W + j) {
            Some(att.flag(a::FILL_W + j))
        } else if nested.is_some() || policy != Policy::Fixed {
            Some(true)
        } else {
            None
        };
        let alignment = if vertical {
            match align & 0x1e0 {
                32 => Some(Align::Start),
                64 => Some(Align::End),
                256 => Some(Align::Baseline),
                _ => None,
            }
        } else {
            match align & 7 {
                2 => Some(Align::End),
                4 => Some(Align::Center),
                _ => None,
            }
        };
        // A nested layout's own limits give way to the sizes that are set, and to its own.
        let (min, max) = (a::MIN_W + j, a::MAX_W + j);
        let (mut minimum, mut maximum) = (n(min), n(max));
        if !props.has(min) {
            minimum = minimum.min(if pref >= 0. { pref } else { f64::INFINITY });
        }
        if props.has(max) {
            minimum = minimum.min(maximum)
        }
        if !props.has(max) {
            maximum = maximum.max(if pref >= 0. { pref } else { implicit }).max(minimum)
        }
        Axis {
            minimum,
            preferred: (pref >= 0.).then_some(pref),
            maximum,
            implicit,
            fill,
            expanding: policy == Policy::Expanding && !att.flag(a::FILL_W + j),
            open: !props.has(max) && !pages && nested.is_some_and(|h| h.empty),
            stretch: (stretch >= 0.).then_some(stretch as u32),
            alignment,
        }
    };
    Item {
        horizontal: axis(false),
        vertical: axis(true),
        visible,
        baseline: item::baseline(c),
        rect: item::geometry(c),
        margins: Insets { left: n(a::LEFT), top: n(a::TOP), right: n(a::RIGHT), bottom: n(a::BOTTOM) },
        row: props.has(a::ROW).then(|| n(a::ROW) as usize),
        column: props.has(a::COLUMN).then(|| n(a::COLUMN) as usize),
        row_span: n(a::ROW_SPAN) as usize,
        column_span: n(a::COLUMN_SPAN) as usize,
    }
}
/// Only what fills its cell can be stretched, which Qt says once, of the items a layout begins with.
fn tell_stretches(c: &Obj) {
    let item = measure(c, false, item::wants_visible(c));
    let sides = [(item.horizontal, "horizontal", "fillWidth"), (item.vertical, "vertical", "fillHeight")];
    for (axis, side, fill) in sides {
        if item.visible && axis.stretch.is_some() && axis.fill != Some(true) {
            c.warn(&format!("{side}StretchFactor requires {fill} to also be set to true"))
        }
    }
}

struct LayoutVisual;
impl item::Visual for LayoutVisual {
    // A frame can come between the steps of an asynchronous creation, when the items have no sizes of their own yet.
    fn polish(&self, o: &Obj) {
        if o.is_complete() {
            arrange(o)
        }
    }
}
fn request(o: &Obj) {
    if let Some(s) = o.state::<State>() {
        s.stale.set(true);
    }
    dux_quick::polish::request(o);
    // The layouts around it put back what a program has placed.
    let mut around = item::parent_item(o);
    while let Some(p) = around
        && let Some(s) = p.state::<State>()
    {
        if s.moved.get() {
            dux_quick::polish::request(&p)
        }
        around = item::parent_item(&p)
    }
}
fn pages(o: &Obj) -> Vec<Obj> {
    item::children(o)
        .into_iter()
        .filter(|c| !c.is_class(&dux_quick::repeater::REPEATER) && !c.is_class(&crate::popup::POPUP))
        .collect()
}
fn follow(o: &Obj) {
    let state = o.state::<State>().unwrap();
    if state.kind == Mode::Stack && o.is_complete() && !state.busy.replace(true) {
        if turn(o, state, &pages(o)) {
            state.turned.set(true)
        }
        state.busy.set(false)
    }
}
/// Follows the pages of a stack as they come, go and change places. Says whether they did.
fn turn(o: &Obj, state: &State, now: &[Obj]) -> bool {
    let old: Vec<_> = state.watches.borrow().iter().map(|(w, _)| w.clone()).collect();
    if !state.watch(o, now) {
        return false;
    }
    let tell = |index: usize, page: &Obj, current: f64| {
        page.attached(&STACK_ATTACHED).set_together(&[
            (page::INDEX, index.into()),
            (page::CURRENT, (current == index as f64).into()),
            (page::LAYOUT, o.clone().into()),
        ])
    };
    let chosen = state.chosen.get();
    let show = |index: usize, page: &Obj, current: f64| page.set(i::VISIBLE, current == index as f64);
    if old.len() <= now.len() && old.iter().zip(now).all(|(w, c)| w.is(c)) {
        let current = match o.num(stack::CURRENT) {
            -1. if old.is_empty() && !state.chosen.get() => 0.,
            current => current,
        };
        for (index, page) in now.iter().enumerate().skip(old.len()) {
            tell(index, page, current);
            // They came one by one, and those before the last are done with.
            if index + 1 < now.len() || index > old.len() {
                show(index, page, current)
            }
        }
        if now.len() == 1 {
            o.set(stack::CURRENT, current)
        }
        o.set_together(&[(stack::COUNT, now.len().into()), (stack::CURRENT, current.into())]);
        state.chosen.set(chosen)
    } else {
        for page in old.iter().filter_map(|w| w.upgrade()).filter(|c| !now.contains(c)) {
            if let Some(a) = page.attached_if(&STACK_ATTACHED)
                && a.obj(page::LAYOUT).as_ref() == Some(o)
            {
                a.set_together(&[
                    (page::INDEX, (-1).into()),
                    (page::CURRENT, false.into()),
                    (page::LAYOUT, Value::Null),
                ]);
                if item::parent_item(&page).is_none() {
                    page.set(i::VISIBLE, false)
                }
            }
        }
        // It stays with the page in sight, and out of sight with the number.
        if let Some(index) = now.iter().position(|c| c.flag(i::VISIBLE)) {
            o.set(stack::CURRENT, index)
        } else if now.is_empty() && !chosen {
            o.set(stack::CURRENT, -1);
            state.chosen.set(false)
        }
        o.set(stack::COUNT, now.len())
    }
    for (index, page) in now.iter().enumerate().filter(|(_, c)| !c.is_destroyed()) {
        let current = o.num(stack::CURRENT);
        tell(index, page, current);
        show(index, page, current)
    }
    true
}
fn arrange(o: &Obj) {
    lay_out(o, true)
}
/// Without `places` its children only move if that changes its size.
fn lay_out(o: &Obj, places: bool) {
    let state = o.state::<State>().unwrap();
    if state.busy.replace(true) {
        return;
    }
    let stale = state.stale.replace(false);
    state.moved.set(false);
    let children = pages(o);
    let others = match state.kind {
        Mode::Stack => turn(o, state, &children) | state.turned.take(),
        _ => state.watch(o, &children),
    };
    if others || stale && state.kind != Mode::Stack {
        // Qt says it anew each time it asks its items for their sizes.
        for c in children.iter().filter(|c| anchor_lines::is_anchored(c)) {
            let instead = match o.is_class(&flex::FLEX) {
                true => "FlexboxLayout alignment properties",
                false => "Layout.alignment",
            };
            c.warn(&format!(
                "Detected anchors on an item that is managed by a layout. This is undefined behavior; use {instead} \
                 instead."
            ))
        }
    }
    if o.is_class(&flex::FLEX) {
        flex::arrange(o, children, state);
        state.busy.set(false);
        return;
    }
    let l = state.settings(o);
    let mut inputs = state.inputs.take();
    let mut counted = state.counted.take();
    if others || stale || counted.len() != children.len() {
        counted.clear();
        counted.extend(children.iter().map(item::wants_visible));
    }
    let shows = |(c, counted): (&Obj, &bool)| measure(c, state.kind == Mode::Stack, *counted && item::wants_visible(c));
    inputs.extend(children.iter().zip(&counted).map(shows));
    state.counted.replace(counted);
    let size = || Size::new(o.num(i::WIDTH), o.num(i::HEIGHT));
    let before = size();
    let hints = l.arrange(before, &mut inputs, &mut state.scratch.borrow_mut());
    // A size written over it stays until something in it changes, in a stack until its pages want another.
    if state.hints.replace(hints).preferred != hints.preferred || stale && state.kind != Mode::Stack {
        item::set_implicit_size(o, hints.preferred.w, hints.preferred.h);
    }
    let a = o.attached(&ATTACHED);
    let props = a.state::<Attached>().unwrap();
    for (slot, value) in [
        (a::MIN_W, hints.minimum.w),
        (a::MIN_H, hints.minimum.h),
        (a::MAX_W, hints.maximum.w),
        (a::MAX_H, hints.maximum.h),
    ] {
        props.inherit(&a, slot, value)
    }
    let after = size();
    if before != after {
        l.arrange(after, &mut inputs, &mut state.scratch.borrow_mut());
    }
    let places = places || before != after;
    state.placed.set(if places { after } else { UNPLACED });
    let complaints = std::mem::take(&mut state.scratch.borrow_mut().complaints);
    if *state.complaints.borrow() != complaints {
        for (n, text) in &complaints {
            children[*n].warn(text);
        }
        state.complaints.replace(complaints);
    }
    // One with less than no room leaves its children as they are.
    let has_room = after.w >= 0. && after.h >= 0.;
    for (index, (c, input)) in children.iter().zip(inputs.drain(..)).enumerate() {
        if c.is_destroyed() {
            continue;
        }
        if l.kind == Mode::Stack {
            let page = c.attached(&STACK_ATTACHED);
            let turned = page.num(page::INDEX) == -1. || page.get(page::CURRENT).truthy() != input.visible;
            page.set_together(&[
                (page::INDEX, index.into()),
                (page::CURRENT, input.visible.into()),
                (page::LAYOUT, o.clone().into()),
            ]);
            // What a program does with it in between stays.
            if turned {
                c.set(i::VISIBLE, input.visible)
            }
        }
        if !(places && has_room && input.visible) {
            continue;
        }
        if item::geometry(c) != input.rect {
            item::set_geometry(c, input.rect)
        }
        // Also what a program has moved in a page goes back.
        let again = |s: &State| !s.placed.get().w.is_finite() || state.kind == Mode::Stack && s.moved.get();
        if c.state::<State>().is_some_and(|s| again(s) && !s.busy.get()) {
            arrange(c)
        }
    }
    state.inputs.replace(inputs);
    state.busy.set(false)
}
impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &LayoutVisual);
        item::watch(o, |o, change| {
            if change == Change::Children && o.is_class(&flex::FLEX) {
                flex::count_changed(o)
            }
            if matches!(change, Change::Children | Change::Order) {
                follow(o);
                request(o)
            }
        });
    }
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if self.kind != Mode::Stack || slot != stack::CURRENT || o.is_complete() {
            return Some(value);
        }
        o.set_unheard(slot, value);
        None
    }
    fn complete(&self, o: &Obj) {
        self.stale.set(true);
        self.chosen.set(self.kind == Mode::Stack && o.num(stack::CURRENT) != -1.);
        // The layout around it gives it a size.
        lay_out(o, !item::parent_item(o).is_some_and(|p| p.state::<State>().is_some()));
        if matches!(self.kind, Mode::Row | Mode::Column | Mode::Grid) && !o.is_class(&flex::FLEX) {
            pages(o).iter().for_each(tell_stretches)
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if self.kind == Mode::Stack && slot == stack::CURRENT {
            self.chosen.set(true)
        }
        if !o.is_complete() || self.busy.get() {
            return;
        }
        if self.kind == Mode::Stack && slot == stack::CURRENT {
            self.stale.set(true);
            arrange(o)
        } else if slot >= ITEM.slot_count() {
            request(o)
        }
    }
    // Everyone hears of the new size before the children get their places in it.
    fn announced(&self, o: &Obj, slot: Slot) {
        // A move puts what a program has placed back too.
        let moved = matches!(slot, i::X | i::Y) && self.moved.get();
        if !(moved || matches!(slot, i::WIDTH | i::HEIGHT)) || !o.is_complete() || self.busy.get() {
            return;
        }
        if self.stale.get() {
            request(o)
        } else if moved || self.placed.get() != Size::new(o.num(i::WIDTH), o.num(i::HEIGHT)) {
            arrange(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.clear()
    }
}
