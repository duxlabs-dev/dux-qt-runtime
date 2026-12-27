//! A text area in a Flickable has two sizes. The document sets the scroll range,
//! while the input surface must cover the whole viewport, even below the last line.
use crate::{
    field_presses::{self, Presses},
    hovering::{self, Hovering},
    inherited_font,
};
use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, WeakObj, class};
use dux_quick::{
    field::{self, field as f},
    flickable::{FLICKABLE, content_item, flickable as v},
    fonts,
    item::{self, item as i},
    scene,
    text::{TEXT, text},
    text_edit::TEXT_EDIT,
    text_input::TEXT_INPUT,
};
use dux_scene::{CursorShape, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub fn register(e: &Engine) {
    e.register("Dux.Controls.Fields", &[], &[("FieldBase", &LINE), ("AreaBase", &AREA), ("LabelBase", &LABEL)]);
}
class! {
    pub(crate) LINE "TextField":TEXT_INPUT,mod line{
        state: |_|Rc::new(Line::default());
        freed: ["implicitWidth", "implicitHeight"];
        props{FOCUS_REASON "focusReason":Ty::Int=>Def::Num(7.);HOVER_ENABLED "hoverEnabled":Ty::Bool,flag::RESET;HOVERED "hovered":Ty::Bool,flag::READONLY;}
        signals{PRESSED "pressed"("event");RELEASED "released"("event");HELD "pressAndHold"("event");
            WIDTH "implicitWidthChanged3";HEIGHT "implicitHeightChanged3";}
    }
}
/// What the two kinds of fields call the same, each in slots of its own.
pub(crate) struct Signals {
    pub pressed: SigId,
    pub released: SigId,
    pub held: SigId,
    pub hovered: Slot,
    pub focus_reason: Slot,
}
static OF_LINE: Signals = Signals {
    pressed: line::PRESSED,
    released: line::RELEASED,
    held: line::HELD,
    hovered: line::HOVERED,
    focus_reason: line::FOCUS_REASON,
};
static OF_AREA: Signals = Signals {
    pressed: area::PRESSED,
    released: area::RELEASED,
    held: area::HELD,
    hovered: area::HOVERED,
    focus_reason: area::FOCUS_REASON,
};
pub(crate) fn signals(o: &Obj) -> &'static Signals {
    if o.is_class(&AREA) { &OF_AREA } else { &OF_LINE }
}
pub(crate) fn presses(o: &Obj) -> Option<&Presses> {
    o.state::<Line>().map(|l| &l.presses).or_else(|| o.state::<Area>().map(|a| &a.presses))
}
pub(crate) fn hovering(o: &Obj) -> Option<&Hovering> {
    o.state::<Line>().map(|l| &l.hovering).or_else(|| o.state::<Area>().map(|a| &a.hovering))
}
fn filtered(o: &Obj, s: Slot, v: Value, hover: Slot) -> Option<Value> {
    if s == hover {
        hovering::written(o)
    }
    if s == f::FONT {
        return inherited_font::filter(o, s, v);
    }
    Some(v)
}
fn was_reset(o: &Obj, s: Slot, hover: Slot) -> bool {
    let is_hover = s == hover;
    if is_hover {
        hovering::reset(o)
    }
    is_hover
}
#[derive(Default)]
struct Line {
    presses: Presses,
    hovering: Hovering,
}
impl Native for Line {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        filtered(o, s, v, line::HOVER_ENABLED)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        was_reset(o, s, line::HOVER_ENABLED)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            line::HOVER_ENABLED => hovering::changed(o, s),
            f::FONT => inherited_font::changed(o),
            i::PARENT => {
                if o.is_complete() {
                    hovering::inherit(o)
                }
                inherited_font::inherit(o);
            }
            _ => {}
        }
    }
    fn complete(&self, o: &Obj) {
        hovering::inherit(o);
        inherited_font::inherit(o);
    }
    fn begin(&self, o: &Obj) {
        field_presses::begin(o);
        item::inherits_font(o);
        o.on(SigId::changed(i::IMPLICIT_WIDTH), |o, _| o.emit(line::WIDTH, &[]));
        o.on(SigId::changed(i::IMPLICIT_HEIGHT), |o, _| o.emit(line::HEIGHT, &[]));
        scene::set_cursor(o, Some(CursorShape(4)));
        // Styles give the size. Without one there is none, whatever the text.
        item::set_implicit_size(o, 0., 0.)
    }
}
class! {
    pub(crate) AREA "TextArea":TEXT_EDIT,mod area{
        state: |_|Rc::new(Area::default());
        attached:ATTACHED;
        freed: ["implicitWidth", "implicitHeight"];
        props{VIEW "_viewport":Ty::Object("Item"),flag::READONLY;FOCUS_REASON "focusReason":Ty::Int=>Def::Num(7.);
            HOVER_ENABLED "hoverEnabled":Ty::Bool,flag::RESET;HOVERED "hovered":Ty::Bool,flag::READONLY;}
        signals{PRESSED "pressed"("event");RELEASED "released"("event");HELD "pressAndHold"("event");
            WIDTH "implicitWidthChanged3";HEIGHT "implicitHeightChanged3";}
    }
}
class! {
    ATTACHED "TextAreaAttached",mod attached{
        state: |_|Rc::new(Attached);
        props{FIELD "flickable":Ty::Object("TextArea");}
    }
}
struct Attached;
impl Native for Attached {
    fn changed(&self, a: &Obj, _: Slot, old: &Value) {
        let Some(view) = a.parent() else { return };
        if !view.is_class(&FLICKABLE) {
            view.warn("TextArea.flickable must be attached to a Flickable");
            return;
        }
        if let Some(previous) = old.as_object()
            && previous.obj(area::VIEW).as_ref() == Some(&view)
        {
            detach(&previous);
            item::set_parent_item(&previous, None);
        }
        if let Some(field) = a.obj(attached::FIELD) {
            attach(&view, &field)
        }
    }
}
#[derive(Default)]
struct Area {
    ready: Cell<bool>,
    sizing: Cell<bool>,
    watch: RefCell<Option<(WeakObj, u64)>>,
    presses: Presses,
    hovering: Hovering,
}
fn detach(o: &Obj) {
    if let Some(state) = o.state::<Area>()
        && let Some((old, id)) = state.watch.take()
        && let Some(old) = old.upgrade()
    {
        item::unwatch(&old, id);
        o.set(area::VIEW, Value::Null)
    }
}
pub(crate) fn attach(view: &Obj, o: &Obj) {
    let Some(state) = o.state::<Area>() else { return };
    if o.obj(area::VIEW).as_ref() == Some(view) {
        return;
    }
    detach(o);
    o.set(area::VIEW, view.clone());
    item::set_parent_item(o, content_item(view).as_ref());
    let weak = o.downgrade();
    let id = item::watch(view, move |_, change| {
        if let Some(o) = weak.upgrade() {
            match change {
                item::Change::Geometry(_) => resize(&o),
                item::Change::Destroyed => detach(&o),
                _ => {}
            }
        }
    });
    state.watch.replace(Some((view.downgrade(), id)));
    // The viewport owns the editor geometry even before its anchors settle.
    // Claim zero dimensions too, so implicit size changes cannot reflow text
    // in the middle of evaluating the style's implicit size bindings.
    item::set_size(o, view.num(i::WIDTH), view.num(i::HEIGHT));
    if !state.ready.get() {
        // The cursor of what is still being made is at the very start, before the padding.
        view.set(v::CONTENT_X, -o.stored_num(f::LEFT_PADDING));
        view.set(v::CONTENT_Y, -o.stored_num(f::TOP_PADDING));
    }
    resize(o);
}
fn resize(o: &Obj) {
    let Some(view) = o.obj(area::VIEW) else { return };
    let state = o.state::<Area>().unwrap();
    // The attached object can be installed before the font metrics and the
    // editor have completed. Reading implicit dimensions then forces bindings.
    if !state.ready.get() || state.sizing.replace(true) {
        return;
    }
    let width = view.num(i::WIDTH);
    let height = view.num(i::HEIGHT);
    // A wrapped document needs its width before TextEdit can measure its lines.
    let wrap = o.num(f::WRAP) != 0.;
    let w = if wrap { width } else { width.max(o.num(i::IMPLICIT_WIDTH)) };
    let before = o.num(i::WIDTH);
    if before != w {
        o.set(i::WIDTH, w)
    }
    let (cw, ch) = (o.num(i::IMPLICIT_WIDTH), o.num(i::IMPLICIT_HEIGHT));
    let h = height.max(ch);
    let resized = o.num(i::HEIGHT) != h || before != w;
    if o.num(i::HEIGHT) != h {
        o.set(i::HEIGHT, h)
    }
    view.set_together(&[(v::CONTENT_WIDTH, cw.into()), (v::CONTENT_HEIGHT, ch.into())]);
    state.sizing.set(false);
    if resized {
        reveal(o)
    }
}
/// Scrolls to the cursor, as far as Qt does: also in a view without a size, and past the edges by the padding.
fn reveal(o: &Obj) {
    let Some(view) = o.obj(area::VIEW) else { return };
    let Value::Rect(r) = o.get(f::CURSOR_RECTANGLE) else { return };
    let at = o.num(f::CURSOR_POSITION);
    // The next character on the line has to be seen as well.
    let next = if at < o.num(f::LENGTH) { field::rectangle_at(o, at + 1.) } else { Rect::default() };
    let right = if next.y == r.y && next.right() >= edge(o, &view, 0) { next.right() } else { r.right() };
    for (axis, start, end) in [(0, r.x, right), (1, r.y, r.bottom())] {
        let [slot, _, before, after] = SIDES[axis];
        let extent = view.num(SIDES[axis][1]);
        if start <= view.num(slot) + o.num(before) {
            view.set(slot, start - o.num(before))
        } else if end >= edge(o, &view, axis) {
            view.set(slot, end - extent + o.num(after))
        }
    }
}
const SIDES: [[Slot; 4]; 2] = [
    [v::CONTENT_X, i::WIDTH, f::LEFT_PADDING, f::RIGHT_PADDING],
    [v::CONTENT_Y, i::HEIGHT, f::TOP_PADDING, f::BOTTOM_PADDING],
];
fn edge(o: &Obj, view: &Obj, axis: usize) -> f64 {
    let [offset, extent, _, after] = SIDES[axis];
    view.num(offset) + view.num(extent) - o.num(after)
}
impl Native for Area {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        filtered(o, s, v, area::HOVER_ENABLED)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        was_reset(o, s, area::HOVER_ENABLED)
    }
    fn begin(&self, o: &Obj) {
        field_presses::begin(o);
        item::inherits_font(o);
        // Up to a style, as with a field, but it starts with a line of the application's font.
        let line = Obj::of(o.engine(), &fonts::FONT_METRICS).num(fonts::metrics::HEIGHT);
        item::set_implicit_size(o, 0., line.ceil());
        o.on(SigId::changed(i::IMPLICIT_WIDTH), |o, _| o.emit(area::WIDTH, &[]));
        o.on(SigId::changed(i::IMPLICIT_HEIGHT), |o, _| o.emit(area::HEIGHT, &[]));
        o.on(SigId::changed(f::CURSOR_RECTANGLE), |o, _| {
            if o.state::<Area>().is_some_and(|s| s.ready.get()) {
                reveal(o)
            }
        });
    }
    fn complete(&self, o: &Obj) {
        self.ready.set(true);
        hovering::inherit(o);
        inherited_font::inherit(o);
        resize(o);
        // Qt tells of the cursor when the size changes, and once more for a text.
        if o.num(f::LENGTH) > 0. {
            reveal(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == area::HOVER_ENABLED {
            return hovering::changed(o, s);
        }
        match s {
            f::FONT => inherited_font::changed(o),
            i::PARENT => _ = inherited_font::inherit(o),
            _ => {}
        }
        if !o.is_complete() || self.sizing.get() {
            return;
        }
        match s {
            i::PARENT => hovering::inherit(o),
            i::IMPLICIT_WIDTH | i::IMPLICIT_HEIGHT | f::WRAP => resize(o),
            _ => {}
        }
    }
    fn leaving(&self, o: &Obj) {
        detach(o)
    }
}

class! {
    pub(crate) LABEL "Label": TEXT, mod own_label {
        state: |_| Rc::new(Label);
        props {}
    }
}
struct Label;
impl Native for Label {
    fn begin(&self, o: &Obj) {
        item::inherits_font(o)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == text::FONT { inherited_font::filter(o, s, v) } else { Some(v) }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            text::FONT => inherited_font::changed(o),
            i::PARENT => _ = inherited_font::inherit(o),
            _ => {}
        }
    }
    fn complete(&self, o: &Obj) {
        inherited_font::inherit(o);
    }
}
