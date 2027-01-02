//! Attached bars synchronize their normalized position with a Flickable in both directions.
use crate::{
    control::{CONTROL, PANE, c, pane},
    done, register_types,
    scroll_fade::Fade,
};
use dux_engine::{Atom, Ends, Engine, Items, Native, Obj, SigId, Slot, Value, WeakObj, class};
use dux_quick::flickable::{self, FLICKABLE, flickable as f};
use dux_quick::item::{self, item as i};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};
pub fn register(e: &Engine) {
    register_types!(e, &[("ScrollBar", &BAR), ("ScrollIndicator", &INDICATOR), ("ScrollView", &VIEW)])
}

class! {
    pub BAR "ScrollBar": CONTROL, mod bar {
        state: |_| Rc::new(Bar::default());
        attached: ATT;
        props {
            DECREASE "__decreaseVisual": Ty::Group(&crate::ranges::INDICATOR),flag::READONLY | flag::FINAL;
            INCREASE "__increaseVisual": Ty::Group(&crate::ranges::INDICATOR),flag::READONLY | flag::FINAL;
            SIZE "size": Ty::Real, flag::FINAL;
            POSITION "position": Ty::Real, flag::FINAL;
            STEP "stepSize": Ty::Real, flag::FINAL;
            ACTIVE "active": Ty::Bool, flag::FINAL;
            PRESSED "pressed": Ty::Bool, flag::READONLY | flag::FINAL;
            ORIENTATION "orientation": Ty::Int, flag::FINAL => Def::Num(2.);
            SNAP "snapMode": Ty::Int, flag::FINAL;
            INTERACTIVE "interactive": Ty::Bool, flag::RESET | flag::FINAL => Def::Bool(true);
            POLICY "policy": Ty::Int, flag::FINAL;
            HORIZ "horizontal": Ty::Bool, flag::READONLY | flag::FINAL;
            VERT "vertical": Ty::Bool, flag::READONLY | flag::FINAL => Def::Bool(true);
            MINIMUM "minimumSize": Ty::Real, flag::FINAL;
            VISUAL_SIZE "visualSize": Ty::Real, flag::READONLY | flag::FINAL;
            VISUAL_POS "visualPosition": Ty::Real, flag::READONLY | flag::FINAL;
        }
        methods {
            "setPosition(double)" => |o,a| {o.set(bar::POSITION,crate::number(a,0));done()};
            "setSize(double)" => |o,a| {o.set(bar::SIZE,crate::number(a,0));done()};
            "increase()" => |o, _| {
                step(o, 1.);
                done()
            };
            "decrease()" => |o, _| {
                step(o, -1.);
                done()
            };
        }
        enums {
            "SnapMode" { NoSnap = 0, SnapAlways = 1, SnapOnRelease = 2 }
            "Policy" { AsNeeded = 0, AlwaysOff = 1, AlwaysOn = 2 }
        }
    }
}

class! {
    pub INDICATOR "ScrollIndicator": BAR, mod indicator {
        attached: INDICATOR_ATT;
    }
}

class! {
    pub(crate) ATT "ScrollBarAttached", mod attached {
        state: |_| Rc::new(Attached::default());
        props {
            X "horizontal": Ty::Object("ScrollBar");
            Y "vertical": Ty::Object("ScrollBar");
        }
    }
}

class! {
    pub(crate) INDICATOR_ATT "ScrollIndicatorAttached", mod indicator_attached {
        state: |_| Rc::new(Attached::default());
        props {
            X "horizontal": Ty::Object("ScrollIndicator");
            Y "vertical": Ty::Object("ScrollIndicator");
        }
    }
}

class! {
    pub VIEW "ScrollView": PANE, mod view {
        state: |_| Rc::new(View::default());
        props {
            W "effectiveScrollBarWidth": Ty::Real, flag::READONLY | flag::FINAL;
            H "effectiveScrollBarHeight": Ty::Real, flag::READONLY | flag::FINAL;
        }
    }
}

pub(crate) fn step(o: &Obj, d: f64) {
    let mut s = o.num(bar::STEP);
    if s == 0. {
        s = 0.1
    }
    o.set(bar::POSITION, (o.num(bar::POSITION) + d * s).max(0.).min(1. - o.num(bar::SIZE)))
}
/// Accepted wherever there is a bar for it, also at its end.
pub(crate) fn view_key(o: &Obj, vertical: bool, forward: bool) -> bool {
    let Some(b) = o.attached_if(&ATT).and_then(|a| a.obj(if vertical { attached::Y } else { attached::X })) else {
        return false;
    };
    step(&b, if forward { 1. } else { -1. });
    true
}
#[derive(Default)]
struct Bar {
    busy: Cell<bool>,
    custom_min: Cell<bool>,
    grab_offset: Cell<f64>,
    writing: Cell<Option<Slot>>,
    fade: Fade,
}
pub(crate) fn fade(o: &Obj) -> &Fade {
    &o.state::<Bar>().expect("a bar has its state").fade
}
/// The grab is relative to the visible thumb. Convert back to content coordinates
/// before snapping, since a minimum thumb length shortens the track.
pub(crate) fn drag(o: &Obj, point: f64, start: bool, end: bool) {
    let state = o.state::<Bar>().unwrap();
    let pos = o.num(bar::VISUAL_POS);
    let thumb = o.num(bar::VISUAL_SIZE);
    let range = 1. - o.num(bar::SIZE);
    if start {
        let offset = point - pos;
        state.grab_offset.set(if (0. ..=thumb).contains(&offset) { offset } else { thumb / 2. });
    }
    let track = 1. - o.num(bar::MINIMUM).clamp(0., 1.);
    let mut p = point - state.grab_offset.get();
    if range > track && track > 0. {
        p = p * range / track;
    }
    let step = range * o.num(bar::STEP);
    let snap = o.num(bar::SNAP);
    if step > 0. && (snap == 1. || snap == 2. && end) {
        p = (p / step).round() * step
    }
    o.set(bar::POSITION, p.clamp(0., range));
}
impl Bar {
    fn update(&self, o: &Obj) {
        if self.busy.replace(true) {
            return;
        }
        let vertical = o.num(bar::ORIENTATION) == 2.;
        let size = o.num(bar::SIZE);
        if o.state::<crate::Styled>().is_some() && !o.is_class(&INDICATOR) && !self.custom_min.get() {
            let length = o.num(if vertical { i::HEIGHT } else { i::WIDTH });
            let thickness = o.num(if vertical { i::WIDTH } else { i::HEIGHT });
            self.writing.set(Some(bar::MINIMUM));
            o.set(bar::MINIMUM, if length > 0. { (thickness / length).clamp(0., 1.) } else { 1. });
        }
        let min = o.num(bar::MINIMUM).clamp(0., 1.);
        let position = o.num(bar::POSITION);
        let adjusted = if size < min { position / (1. - size) * (1. - min) } else { position };
        let pos = adjusted.clamp(0., 1. - min);
        let visual = (size + adjusted.min(0.)).min(1. - adjusted.max(0.)).max(min);
        o.set_together(&[
            (bar::HORIZ, (!vertical).into()),
            (bar::VERT, vertical.into()),
            (bar::VISUAL_SIZE, visual.into()),
            (bar::VISUAL_POS, pos.max(0.).into()),
        ]);
        if let Some(c) = o.obj(c::CONTENT) {
            let w = o.num(c::AVAILABLE_W);
            let h = o.num(c::AVAILABLE_H);
            let (x, y) = (o.num(c::LEFT), o.num(c::TOP));
            item::set_geometry(
                &c,
                if vertical {
                    dux_scene::Rect::new(x, y + pos.max(0.) * h, w, visual * h)
                } else {
                    dux_scene::Rect::new(x + pos.max(0.) * w, y, visual * w, h)
                },
            )
        }
        self.busy.set(false);
        item::update(o)
    }
}
pub(crate) fn layout(o: &Obj) {
    if let Some(bar) = o.state::<Bar>() {
        bar.update(o)
    }
}
impl Native for Bar {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if matches!(s, bar::SIZE | bar::MINIMUM | bar::POSITION | bar::STEP) && !v.number().is_finite() {
            return None;
        }
        if s == bar::SIZE {
            return Some(v.number().clamp(0., 1.).into());
        }
        if self.writing.get() == Some(s) {
            self.writing.set(None)
        } else if s == bar::MINIMUM {
            self.custom_min.set(true)
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        self.update(o);
        self.fade.update(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == bar::PRESSED || s == c::HOVERED {
            o.set(bar::ACTIVE, o.flag(bar::PRESSED) || o.flag(c::HOVERED));
        }
        if matches!(s, bar::ACTIVE | bar::POLICY | bar::SIZE) {
            self.fade.update(o)
        }
        if matches!(s, c::CONTENT | c::BACKGROUND) {
            self.fade.joined(o, s)
        }
        if s == bar::POLICY && o.state::<crate::Styled>().is_some() && o.binding(i::VISIBLE).is_none() {
            o.set(i::VISIBLE, o.num(s) != 1.)
        }
        if s == bar::SIZE && o.num(bar::POSITION) > 1. - o.num(bar::SIZE) {
            o.set(bar::POSITION, 1. - o.num(bar::SIZE))
        }
        if o.is_complete()
            && matches!(
                s,
                bar::POSITION
                    | bar::SIZE
                    | bar::ORIENTATION
                    | bar::MINIMUM
                    | bar::POLICY
                    | i::WIDTH
                    | i::HEIGHT
                    | c::AVAILABLE_W
                    | c::AVAILABLE_H
            )
        {
            self.update(o)
        }
    }
}
/// What makes an attached bar find its place at the view's edge again.
#[derive(Clone, Copy, PartialEq)]
enum Cause {
    /// It was attached, or has another thickness of its own.
    Bar,
    /// It moved or got another size.
    Moved,
    /// The view has another size than this.
    View(f64),
}

/// Puts a bar along the edge of its view, unless it is a child of another item. One that was moved elsewhere only
/// follows the view's length.
fn along_edge(view: &Obj, b: &Obj, vertical: bool, cause: Cause) {
    let (length, across, at) = if vertical { (i::HEIGHT, i::WIDTH, i::X) } else { (i::WIDTH, i::HEIGHT, i::Y) };
    if item::parent_item(b).as_ref() != Some(view) {
        return;
    }
    let (now, mut own) = (b.stored_num(at), b.stored_num(across));
    if own == 0. && matches!(cause, Cause::View(_)) && !b.is_complete() && b.state::<crate::Styled>().is_some() {
        own = padding(b, vertical);
    }
    let moves = match cause {
        Cause::Bar => true,
        _ if own <= 0. => return,
        Cause::Moved => now == 0.,
        Cause::View(before) => now == 0. || now == before - own,
    };
    if b.binding(length).is_none() {
        b.set(length, view.stored_num(length));
    }
    if moves && b.binding(at).is_none() {
        b.set(at, view.stored_num(across) - own);
    }
}

/// What the padding of a bar adds to its thickness.
fn padding(b: &Obj, vertical: bool) -> f64 {
    let sides = if vertical { [c::LEFT, c::RIGHT] } else { [c::TOP, c::BOTTOM] };
    sides.iter().map(|s| b.stored_num(*s)).sum()
}

/// Qt's styled bar is as thick as its padding until its parts are made, and gets its first place with that.
fn first_place(view: &Obj, b: &Obj, vertical: bool) {
    let (across, at) = if vertical { (i::WIDTH, i::X) } else { (i::HEIGHT, i::Y) };
    if b.binding(at).is_none() && b.stored_num(across) == 0. && item::parent_item(b).as_ref() == Some(view) {
        b.set(at, view.stored_num(across) - padding(b, vertical));
    }
}

/// The bar that a style gives a view which has none of its own.
fn styled_bar(view: &Obj, s: Slot) -> Obj {
    let known = view.state::<View>().expect("a view has its state");
    let mut styled = known.styled.get();
    styled[usize::from(s == attached::Y)] = true;
    known.styled.set(styled);
    let b = crate::child(view, &BAR);
    b.set(c::PADDING, 2.);
    item::set_implicit_size(&b, 10., 10.);
    b.on(SigId::changed(bar::INTERACTIVE), |b, _| {
        let size = if b.flag(bar::INTERACTIVE) { 10. } else { 6. };
        item::set_implicit_size(b, size, size);
    });
    b
}

const OFFSETS: [Slot; 2] = [f::CONTENT_X, f::CONTENT_Y];

/// What a bar's place and size are parts of: where the view can go along `axis`, and how long that is with what it shows.
fn range(view: &Obj, axis: usize) -> (f64, f64) {
    let to = flickable::reach(view, axis);
    (to.min, to.max - to.min + view.num([i::WIDTH, i::HEIGHT][axis]))
}

struct Attached {
    /// The place that each bar got from its view, which doesn't go back to the view.
    told: [Cell<f64>; 2],
}

impl Default for Attached {
    fn default() -> Self {
        Self { told: [const { Cell::new(f64::NAN) }; 2] }
    }
}

impl Attached {
    /// The Flickable that the bars are about.
    fn view(a: &Obj) -> Option<Obj> {
        let o = a.parent()?;
        let scrolls = a.is_class(&ATT) && o.is_class(&VIEW);
        if scrolls { o.obj(c::CONTENT) } else { Some(o) }.filter(|o| o.is_class(&FLICKABLE))
    }

    /// Whether `b` is still the bar for `view`, which may have been replaced in its ScrollView.
    fn joins(a: &WeakObj, s: Slot, b: &Obj, view: &Obj) -> bool {
        a.upgrade().is_some_and(|a| a.obj(s).as_ref() == Some(b) && Self::view(&a).as_ref() == Some(view))
    }

    /// Gives a bar the place or the size of what its view shows, once that is complete: reading the bounds before would
    /// run bindings too early.
    fn follow(&self, a: &Obj, s: Slot, to: Slot) {
        let (true, Some(view), Some(b)) = (a.is_complete(), Self::view(a), a.obj(s)) else { return };
        let axis = usize::from(s == attached::Y);
        let (start, whole) = range(&view, axis);
        let part =
            if to == bar::SIZE { view.num([i::WIDTH, i::HEIGHT][axis]) } else { view.num(OFFSETS[axis]) - start };
        let part = if whole > 0. { part / whole } else { 0. };
        if to == bar::POSITION {
            self.told[axis].set(part);
        }
        b.set(to, part);
    }

    /// Moves the view to the place of its bar.
    fn lead(view: &Obj, b: &Obj, axis: usize) {
        let (start, whole) = range(view, axis);
        let next = start + whole * b.num(bar::POSITION);
        if (next - view.num(OFFSETS[axis])).abs() > 1e-8 {
            view.set(OFFSETS[axis], next)
        }
    }

    /// The size first: with the place of a view that was put beyond its end, it would take the bar back, and the view.
    fn begin(&self, a: &Obj, s: Slot) {
        self.follow(a, s, bar::SIZE);
        self.follow(a, s, bar::POSITION);
    }
}

impl Native for Attached {
    fn complete(&self, a: &Obj) {
        for s in [attached::X, attached::Y] {
            match (Self::view(a), a.obj(s)) {
                // A bound place comes after the view's, and moves it.
                (Some(view), Some(b)) if b.binding(bar::POSITION).is_some() => {
                    self.follow(a, s, bar::SIZE);
                    Self::lead(&view, &b, usize::from(s == attached::Y));
                }
                _ => self.begin(a, s),
            }
        }
    }
    /// `ScrollBar.vertical.policy: …` in a view is about the style's bar.
    fn make_default(&self, a: &Obj, s: Slot) {
        if let Some(view) = a.parent().filter(|o| o.is_class(&VIEW) && o.state::<crate::Styled>().is_some()) {
            a.set(s, styled_bar(&view, s));
        }
    }
    fn changed(&self, a: &Obj, s: Slot, old: &Value) {
        if let Value::Object(old) = old
            && !old.is_destroyed()
        {
            item::set_parent_item(old, None);
        }
        let (Some(target), Some(b)) = (a.parent(), a.obj(s)) else { return };
        let v = s == attached::Y;
        let owner = target.downgrade();
        // A view leaves a bar that isn't its style's where it is.
        let placed = target.state::<View>().is_none_or(|view| view.styled.get()[usize::from(v)]);
        let Some(target) = Self::view(a) else {
            if !a.is_class(&ATT) {
                target.warn("ScrollIndicator attached property must be attached to a Flickable");
            } else if !target.is_class(&VIEW) {
                target.warn("ScrollBar attached property must be attached to a Flickable or a ScrollView");
            }
            if !target.is_class(&VIEW) && item::is_item(&target) && item::parent_item(&b).is_none() {
                item::set_parent_item(&b, Some(&target));
            }
            return;
        };
        let in_view = owner.is(&target);
        let size = if v { i::HEIGHT } else { i::WIDTH };
        b.set(bar::ORIENTATION, if v { 2 } else { 1 });
        if item::parent_item(&b).is_none() {
            item::set_parent_item(&b, Some(&target))
        }
        let attached = a.downgrade();
        let weak = b.downgrade();
        // A bar of a ScrollView lies along the edge of what it scrolls.
        let lay = move |o: &Obj| {
            if let Some(b) = weak.upgrade()
                && Self::joins(&attached, s, &b, o)
                && !in_view
                && placed
            {
                if b.binding(size).is_none() {
                    b.set(size, o.stored_num(size));
                }
                let (other, pos) = if v { (i::WIDTH, i::X) } else { (i::HEIGHT, i::Y) };
                if b.binding(pos).is_none() && item::parent_item(&b).as_ref() == Some(o) {
                    b.set(pos, o.stored_num(other) - b.stored_num(other))
                }
            }
        };
        lay(&target);
        if let Some(area) = target.group(f::VISIBLE_AREA) {
            let told = if v {
                [("yPosition", bar::POSITION), ("heightRatio", bar::SIZE)]
            } else {
                [("xPosition", bar::POSITION), ("widthRatio", bar::SIZE)]
            };
            for (name, to) in told {
                let Some(slot) = area.ty().slot(Atom::new(name)) else { continue };
                let (weak, view, attached) = (b.downgrade(), target.downgrade(), a.downgrade());
                area.on(SigId::changed(slot), move |_, _| {
                    if let (Some(a), Some(b), Some(view)) = (attached.upgrade(), weak.upgrade(), view.upgrade())
                        && Self::joins(&attached, s, &b, &view)
                    {
                        a.state::<Self>().expect("it has its state").follow(&a, s, to);
                    }
                });
            }
        }
        self.begin(a, s);
        if in_view {
            if b.is_complete() || b.state::<crate::Styled>().is_none() {
                along_edge(&target, &b, v, Cause::Bar);
            } else {
                first_place(&target, &b, v);
                for slot in if v { [c::LEFT, c::RIGHT] } else { [c::TOP, c::BOTTOM] } {
                    let weak = target.downgrade();
                    b.on(SigId::changed(slot), move |b, _| {
                        if !b.is_complete()
                            && let Some(o) = weak.upgrade()
                        {
                            first_place(&o, b, v);
                        }
                    });
                }
            }
            let across = if v { i::WIDTH } else { i::HEIGHT };
            let before = Cell::new(target.stored_num(across));
            // Item changes come before the signals: a binding to the view's size sees the bar in its place.
            let (weak, attached) = (b.downgrade(), a.downgrade());
            item::watch(&target, move |o, change| {
                if !matches!(change, item::Change::Geometry(_)) {
                    return;
                }
                let before = before.replace(o.stored_num(across));
                if let Some(b) = weak.upgrade()
                    && attached.upgrade().and_then(|a| a.obj(s)).as_ref() == Some(&b)
                {
                    along_edge(o, &b, v, Cause::View(before));
                }
            });
            let (weak, attached) = (target.downgrade(), a.downgrade());
            item::watch(&b, move |b, change| {
                let cause = match change {
                    item::Change::ImplicitWidth if v => Cause::Bar,
                    item::Change::ImplicitHeight if !v => Cause::Bar,
                    item::Change::Geometry(_) => Cause::Moved,
                    _ => return,
                };
                if let Some(o) = weak.upgrade()
                    && attached.upgrade().and_then(|a| a.obj(s)).as_ref() == Some(b)
                {
                    along_edge(&o, b, v, cause);
                }
            });
        }
        for slot in [i::WIDTH, i::HEIGHT] {
            let lay = lay.clone();
            target.on(SigId::changed(slot), move |o, _| lay(o));
        }
        let w = target.downgrade();
        for slot in [if v { i::WIDTH } else { i::HEIGHT }, i::VISIBLE, bar::POLICY] {
            let owner = owner.clone();
            let target = w.clone();
            let lay = lay.clone();
            b.on(SigId::changed(slot), move |_, _| {
                if let Some(t) = target.upgrade() {
                    lay(&t)
                }
                if let Some(o) = owner.upgrade()
                    && o.is_class(&VIEW)
                {
                    effective_bars(&o)
                }
            });
        }
        let moving = if v { f::MOVING_VERTICALLY } else { f::MOVING_HORIZONTALLY };
        let (weak, attached) = (b.downgrade(), a.downgrade());
        target.on(SigId::changed(moving), move |t, _| {
            if let Some(b) = weak.upgrade()
                && Self::joins(&attached, s, &b, t)
            {
                b.set(bar::ACTIVE, t.flag(moving) || b.flag(bar::PRESSED) || b.flag(c::HOVERED));
            }
        });
        let attached = a.downgrade();
        b.on(SigId::changed(bar::POSITION), move |b, _| {
            if let (Some(t), Some(a)) = (w.upgrade(), attached.upgrade())
                && Self::joins(&attached, s, b, &t)
            {
                let axis = usize::from(v);
                if a.state::<Self>().is_some_and(|a| a.told[axis].get() != b.num(bar::POSITION)) {
                    Self::lead(&t, b, axis);
                }
            }
        });
    }
}

fn effective_bars(o: &Obj) {
    let Some(a) = o.attached_if(&ATT) else { return };
    let styled = o.state::<View>().map_or([true; 2], |view| view.styled.get());
    let both = [(attached::X, i::HEIGHT, view::H), (attached::Y, i::WIDTH, view::W)];
    for ((slot, size, output), styled) in both.into_iter().zip(styled) {
        let extent = a
            .obj(slot)
            .filter(|b| styled && b.flag(i::VISIBLE) && b.num(bar::POLICY) != 1.)
            .map_or(0., |b| b.num(size));
        o.set(output, extent);
    }
}

#[derive(Default)]
struct View {
    /// The Flickable it made, until another one takes its place. Like in Qt, it keeps its size when it comes back.
    made: RefCell<WeakObj>,
    /// What it scrolled last.
    scrolled: RefCell<WeakObj>,
    ready: Cell<bool>,
    /// Which bars are the style's: the horizontal one, and the vertical one.
    styled: Cell<[bool; 2]>,
    /// The numbers of the items whose size it follows.
    followed: RefCell<HashSet<u64>>,
}

/// Whether what was declared in it is in its place, for a ScrollView.
pub(crate) fn is_ready(o: &Obj) -> bool {
    o.state::<View>().is_none_or(|view| view.ready.get())
}

pub(crate) fn viewport_content(f: &Obj) -> Option<Obj> {
    f.get_named("contentItem")?.as_object()
}

pub(crate) fn content_size(o: &Obj) -> Option<(f64, f64)> {
    let view = o.state::<View>()?;
    if !view.ready.get() {
        return None;
    }
    let f = o.obj(c::CONTENT)?;
    if !view.made.borrow().is(&f) {
        return Some((f.get_named("contentWidth")?.number(), f.get_named("contentHeight")?.number()));
    }
    let content = viewport_content(&f)?;
    let only = item::only_child(&content);
    Some(only.map_or((0., 0.), |only| (only.num(i::IMPLICIT_WIDTH), only.num(i::IMPLICIT_HEIGHT))))
}

/// What is taken out stays in the view, as in Qt.
const DATA: Ends = Ends::Open {
    add: |o, part| {
        View::take_late(o, part);
        change_data(o, |v| v.push(part.clone()))
    },
    take: |o, part| change_data(o, |v| v.retain(|p| p != part)),
};
fn change_data(o: &Obj, f: impl FnOnce(&mut Items)) {
    if let Value::List(data) = o.get(pane::DATA) {
        data.edit(f);
        o.list_changed(pane::DATA)
    }
}
impl View {
    fn make_flickable(&self, o: &Obj) -> Obj {
        let f = crate::child(o, &FLICKABLE);
        f.set(i::CLIP, true);
        f.set(dux_quick::flickable::flickable::PIXEL_ALIGNED, true);
        self.made.replace(f.downgrade());
        o.set(c::CONTENT, f.clone());
        f
    }
    /// Makes `f` what the view and its bars are about.
    fn scroll(&self, o: &Obj, f: &Obj) {
        flickable::drag_by_touch_only(f);
        if !self.made.borrow().is(f) {
            for slot in [f::CONTENT_WIDTH, f::CONTENT_HEIGHT] {
                let weak = o.downgrade();
                f.on(SigId::changed(slot), move |f, _| {
                    if let Some(o) = weak.upgrade().filter(|o| o.obj(c::CONTENT).as_ref() == Some(f)) {
                        crate::control::refresh(&o)
                    }
                });
            }
        }
        crate::control::refresh(o);
        [pane::W, pane::H].into_iter().for_each(|s| Self::update(o, s));
        let a = o.attached(&ATT);
        for slot in [attached::Y, attached::X] {
            // What hears of this can replace it again.
            if o.obj(c::CONTENT).as_ref() != Some(f) {
                return;
            }
            if a.obj(slot).is_none() {
                if o.state::<crate::Styled>().is_none() {
                    continue;
                }
                let b = styled_bar(o, slot);
                item::set_parent_item(&b, Some(f));
                a.set(slot, b)
            } else {
                if self.styled.get()[usize::from(slot == attached::Y)] {
                    item::set_parent_item(&a.obj(slot).expect("just seen"), Some(f));
                }
                a.state::<Attached>().expect("it has its state").changed(&a, slot, &Value::Undefined)
            }
        }
    }
    /// Puts an item into what it scrolls, and follows the size that it would like.
    fn take(&self, o: &Obj, f: &Obj, content: &Obj, part: &Obj) {
        item::set_parent_item(part, Some(content));
        if part.is_class(&crate::fields::AREA) {
            crate::fields::attach(f, part)
        }
        if !self.followed.borrow_mut().insert(part.id()) {
            return;
        }
        let weak = o.downgrade();
        item::watch(part, move |part, change| {
            let Some(o) = weak.upgrade() else { return };
            match change {
                item::Change::ImplicitWidth | item::Change::ImplicitHeight => crate::control::refresh(&o),
                item::Change::Destroyed => _ = o.state::<Self>().unwrap().followed.borrow_mut().remove(&part.id()),
                _ => {}
            }
        });
    }
    /// The same for what a script put into the finished view.
    fn take_late(o: &Obj, part: &Obj) {
        if let Some(view) = o.state::<Self>().filter(|view| view.ready.get())
            && item::is_item(part)
            && let Some(f) = o.obj(c::CONTENT).filter(|f| f != part)
            && let Some(content) = viewport_content(&f)
        {
            let before = item::child_count(&content);
            view.take(o, &f, &content, part);
            // It was or is as large as the only item in it, if there is just one.
            if (1..=2).contains(&item::child_count(&content)) && item::child_count(&content) != before {
                crate::control::refresh(o)
            }
        }
    }
    /// Gives what it scrolls the size that the view has for it, in one direction.
    fn update(o: &Obj, s: Slot) {
        let Some(f) = o.obj(c::CONTENT) else { return };
        let name = if s == pane::W { "contentWidth" } else { "contentHeight" };
        if let Some(slot) = f.ty().slot(Atom::new(name))
            && f.binding(slot).is_none()
            && f.num(slot) != o.num(s)
        {
            f.set(slot, o.num(s))
        }
    }
}
pub(crate) fn set_bars_interactive(o: &Obj, on: bool) {
    let Some(a) = o.attached_if(&ATT) else { return };
    [attached::X, attached::Y].into_iter().filter_map(|s| a.obj(s)).for_each(|b| b.set(bar::INTERACTIVE, on));
}

impl Native for View {
    fn begin(&self, o: &Obj) {
        o.set(c::WHEEL, true);
        dux_quick::scene::set_filters(o, true);
    }
    fn make_default(&self, o: &Obj, s: Slot) {
        if s == c::CONTENT {
            self.make_flickable(o);
        }
    }
    fn complete(&self, o: &Obj) {
        let is_flickable = |f: &Obj| f.is_class(&FLICKABLE);
        let Value::List(children) = o.get(pane::DATA) else { return };
        let existing =
            o.obj(c::CONTENT).filter(is_flickable).or_else(|| children.to_vec().into_iter().find(is_flickable));
        if let Some(f) = &existing {
            o.set(c::CONTENT, f.clone())
        }
        let f = existing.unwrap_or_else(|| self.make_flickable(o));
        if let Some(content) = viewport_content(&f) {
            for part in children.to_vec().iter().filter(|p| **p != f && item::is_item(p)) {
                self.take(o, &f, &content, part)
            }
        }
        self.scrolled.replace(f.downgrade());
        self.ready.set(true);
        crate::control::settle_children(o);
        self.scroll(o, &f);
        if !self.made.borrow().is(&f) || viewport_content(&f).is_some_and(|c| !item::children(&c).is_empty()) {
            effective_bars(o)
        }
    }
    fn ends(&self, s: Slot) -> Option<&'static Ends> {
        (s == pane::DATA).then_some(&DATA)
    }
    fn append(&self, o: &Obj, s: Slot, part: &Obj) -> bool {
        if s == pane::DATA {
            Self::take_late(o, part)
        }
        false
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if self.ready.get() && matches!(s, pane::W | pane::H) {
            effective_bars(o);
            Self::update(o, s)
        }
        if self.ready.get()
            && s == c::CONTENT
            && let Some(f) = o.obj(s).filter(|f| f.is_class(&FLICKABLE))
        {
            self.made.take();
            // The bars are in what it scrolled.
            let last = self.scrolled.replace(f.downgrade()).upgrade();
            for b in o.attached_if(&ATT).into_iter().flat_map(|a| [a.obj(attached::X), a.obj(attached::Y)]).flatten() {
                if item::parent_item(&b) == last {
                    item::set_parent_item(&b, Some(&f));
                }
            }
            self.scroll(o, &f);
        }
    }
}
