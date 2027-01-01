//! Numeric controls. A position is logical and visualPosition includes inversion.
use crate::{
    child,
    control::{CONTROL, PART, c, rect},
    done, number, register_types,
    sliding::{self, Hold},
};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_quick::{
    clock::{self, Subscription},
    item::{self, item as i},
};
use dux_scene::{DisplayList, Point, Rect};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};
pub fn register(e: &Engine) {
    register_types!(
        e,
        &[
            ("Slider", &SLIDER),
            ("ProgressBar", &PROGRESS),
            ("RangeSlider", &RANGE),
            ("SpinBox", &SPIN),
            ("DoubleSpinBox", &DOUBLE),
            ("Dial", &DIAL),
        ],
    );
    e.register("Dux.Controls.Parts", &[], &[("Sight", &SIGHT)]);
}

class! {
    pub(crate) BASE "NumericControl": CONTROL, mod base {
        props {
            FROM "from": Ty::Real, flag::FINAL;
            TO "to": Ty::Real, flag::FINAL => Def::Num(1.);
        }
    }
}

class! {
    pub VALUE "ValueControl": BASE, mod value {
        state: |_| Rc::new(Single::default());
        props {
            VALUE "value": Ty::Real, flag::FINAL;
            POSITION "position": Ty::Real, flag::READONLY | flag::FINAL;
            VISUAL "visualPosition": Ty::Real, flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    pub PROGRESS "ProgressBar": VALUE, mod progress {
        props {
            INDETERMINATE "indeterminate": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub SLIDER "Slider": VALUE, mod slider {
        props {
            STEP "stepSize": Ty::Real, flag::FINAL;
            SNAP "snapMode": Ty::Enum("SnapMode"), flag::FINAL;
            PRESSED "pressed": Ty::Bool, flag::FINAL;
            ORIENTATION "orientation": Ty::Int, flag::FINAL => Def::Num(1.);
            HANDLE "handle": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            LIVE "live": Ty::Bool, flag::FINAL => Def::Bool(true);
            HORIZONTAL "horizontal": Ty::Bool, flag::READONLY | flag::FINAL => Def::Bool(true);
            VERTICAL "vertical": Ty::Bool, flag::READONLY | flag::FINAL;
            TOUCH "touchDragThreshold": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            HANDLE_W "implicitHandleWidth": Ty::Real, flag::READONLY | flag::FINAL;
            HANDLE_H "implicitHandleHeight": Ty::Real, flag::READONLY | flag::FINAL;
        }
        signals {
            MOVED "moved";
        }
        methods {
            "increase()" => |o, _| {
                step(o, 1.);
                done()
            };
            "decrease()" => |o, _| {
                step(o, -1.);
                done()
            };
            "valueAt(double)" => |o, a| Ok(at(o, number(a, 0), o.num(slider::STEP)).into());
        }
        enums {
            "SnapMode" { NoSnap = 0, SnapAlways = 1, SnapOnRelease = 2 }
        }
    }
}

class! {
    pub DIAL "Dial": SLIDER, mod dial {
        props {
            ANGLE "angle": Ty::Real, flag::READONLY | flag::FINAL;
            WRAP "wrap": Ty::Bool, flag::FINAL;
            INPUT "inputMode": Ty::Int, flag::FINAL;
            START "startAngle": Ty::Real, flag::FINAL => Def::Num(-140.);
            END "endAngle": Ty::Real, flag::FINAL => Def::Num(140.);
        }
        signals { WRAPPED "wrapped"("direction"); }
        enums {
            "WrapDirection" { Clockwise=0, CounterClockwise=1 }
            "InputMode" { Circular = 0, Horizontal = 1, Vertical = 2 }
        }
    }
}

pub(crate) fn step(o: &Obj, d: f64) {
    let step = o.num(slider::STEP);
    o.set(value::VALUE, o.num(value::VALUE) + d * if step == 0. { 0.1 } else { step });
}
fn limits(o: &Obj) -> (f64, f64) {
    (o.num(base::FROM), o.num(base::TO))
}
pub(crate) fn at(o: &Obj, p: f64, step: f64) -> f64 {
    let (a, b) = limits(o);
    let d = (b - a) * p;
    a + if step > 0. { (d / step).round() * step } else { d }
}
fn clamp(o: &Obj, v: f64) -> f64 {
    let (a, b) = limits(o);
    v.max(a.min(b)).min(a.max(b))
}
pub(crate) fn position(o: &Obj, v: f64) -> f64 {
    let (a, b) = limits(o);
    if a == b { 0. } else { (v - a) / (b - a) }
}
fn visual(o: &Obj, p: f64, vertical: bool) -> f64 {
    if vertical || o.flag(c::MIRRORED) { 1. - p } else { p }
}
#[derive(Default)]
struct Single {
    hold: Hold,
    busy: Busy,
}
impl Single {
    fn update(o: &Obj) {
        let v = clamp(o, o.num(value::VALUE));
        let p = position(o, v);
        let vertical = o.is_class(&SLIDER) && o.num(slider::ORIENTATION) == 2.;
        o.set_together(&[
            (value::VALUE, v.into()),
            (value::POSITION, p.into()),
            (value::VISUAL, visual(o, p, vertical).into()),
        ]);
        if o.is_class(&SLIDER) {
            o.set(slider::VERTICAL, vertical);
            o.set(slider::HORIZONTAL, !vertical);
            let handle = o.obj(slider::HANDLE);
            if let Some(h) = handle {
                item::set_parent_item(&h, Some(o));
                o.set(slider::HANDLE_W, h.num(i::IMPLICIT_WIDTH));
                o.set(slider::HANDLE_H, h.num(i::IMPLICIT_HEIGHT));
            }
            if o.is_class(&DIAL) {
                o.set(dial::ANGLE, angle(o, p))
            }
        }
        item::update(o)
    }
}
impl Native for Single {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == value::VALUE && o.is_complete() { Some(clamp(o, v.number()).into()) } else { Some(v) }
    }
    fn complete(&self, o: &Obj) {
        Self::update(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        // The blocks begin anew.
        if s == i::VISIBLE || s == progress::INDETERMINATE {
            self.busy.times.take();
        }
        if o.is_complete()
            && (matches!(s, base::FROM | base::TO | value::VALUE | c::MIRRORED) || s >= VALUE.slot_count())
            && !(o.is_class(&DIAL) && s == dial::ANGLE)
            // It stays where it was dragged, between two steps too.
            && !(o.is_class(&SLIDER) && s == slider::PRESSED)
        {
            Self::update(o)
        }
    }
}

class! {SIGHT "Sight":dux_engine::builtin::QT_OBJECT,mod sight{
    kind: Kind::Singleton;
    props{}
    methods{
        "isUnopened(QQuickItem*)"=>|_,a|Ok(a.first().and_then(Value::as_object).is_some_and(|o|dux_quick::scene::is_unopened(&o)).into());
    }
}}
/// The blocks that run through an indeterminate bar. As in Qt, drawing them asks for the next frame, so they rest when
/// nobody draws the bar any more: while it, an item around it or its window is hidden.
#[derive(Default)]
struct Busy {
    /// When they began, and the time they are drawn at.
    times: Cell<Option<(Instant, Instant)>>,
    frames: RefCell<Option<Subscription>>,
    /// Frames since they were last drawn.
    unseen: Cell<u8>,
}
impl Busy {
    /// Milliseconds since they began.
    fn elapsed(&self, o: &Obj) -> f64 {
        self.unseen.set(0);
        if self.frames.borrow().is_none() {
            let now = clock::now(o.engine());
            self.times.set(Some((self.times.get().map_or(now, |(began, _)| began), now)));
            let me = o.downgrade();
            let frames = clock::subscribe_seen(o.engine(), move |now| {
                let Some(o) = me.upgrade() else { return };
                let busy = &o.state::<Single>().unwrap().busy;
                // The clock's timer may tick once more between two frames of the window.
                let unseen = busy.unseen.get() + 1;
                if unseen > 2 {
                    busy.frames.take();
                    return;
                }
                busy.unseen.set(unseen);
                busy.times.set(busy.times.get().map(|(began, _)| (began, now)));
                item::update(&o)
            });
            self.frames.replace(Some(frames));
        }
        let (began, now) = self.times.get().unwrap_or_else(|| {
            let now = clock::now(o.engine());
            (now, now)
        });
        self.times.set(Some((began, now)));
        now.saturating_duration_since(began).as_secs_f64() * 1000.
    }
}
/// Where four blocks of 16 begin in a bar of this width, as measured in Qt: they come in from the left ever faster, rest
/// side by side in the middle and leave to the right one after the other.
fn blocks(width: f64, ms: f64) -> [f64; 4] {
    const REST: f64 = 1600.;
    const LEAVE: f64 = 2400.;
    let t = ms % 4000.;
    std::array::from_fn(|n| {
        let after = (3 - n) as f64;
        let rest = width / 2. - 38. + 20. * n as f64;
        if t < REST {
            rest.min(width * t * t / 1.6e6 - 16. - 64. * after)
        } else {
            rest.max(width / 2. + 22. + width * (t - LEAVE).max(0.) / 1000. - 68. * after)
        }
    })
}

class! {
    pub RANGE "RangeSlider": BASE, mod range {
        state: |_| Rc::new(Pair::default());
        props {
            FIRST "first": Ty::Group(&NODE), flag::READONLY | flag::FINAL;
            SECOND "second": Ty::Group(&NODE), flag::READONLY | flag::FINAL;
            STEP "stepSize": Ty::Real, flag::FINAL;
            SNAP "snapMode": Ty::Enum("SnapMode"), flag::FINAL;
            ORIENTATION "orientation": Ty::Int, flag::FINAL => Def::Num(1.);
            LIVE "live": Ty::Bool, flag::FINAL => Def::Bool(true);
            HORIZONTAL "horizontal": Ty::Bool, flag::READONLY | flag::FINAL => Def::Bool(true);
            VERTICAL "vertical": Ty::Bool, flag::READONLY | flag::FINAL;
            TOUCH "touchDragThreshold": Ty::Real, flag::RESET | flag::FINAL => Def::Num(-1.);
            CROSS "crossingEnabled": Ty::Bool;
            CROSSED "handlesCrossed": Ty::Bool, flag::READONLY;
            FIRST_VALUE "effectiveFirstValue": Ty::Real, flag::READONLY;
            SECOND_VALUE "effectiveSecondValue": Ty::Real, flag::READONLY => Def::Num(1.);
        }
        methods {
            "setValues(double,double)" => |o, a| {
                pair(o, number(a, 0), number(a, 1));
                done()
            };
            "valueAt(double)" => |o, a| Ok(at(o, number(a, 0), o.num(range::STEP)).into());
        }
        enums {
            "SnapMode" { NoSnap = 0, SnapAlways = 1, SnapOnRelease = 2 }
        }
    }
}

class! {
    pub(crate) NODE "RangeSliderNode", mod node {
        state: |_| Rc::new(Node::default());
        props {
            VALUE "value": Ty::Real;
            POSITION "position": Ty::Real, flag::READONLY;
            VISUAL "visualPosition": Ty::Real, flag::READONLY;
            HANDLE "handle": Ty::Object("Item"), flag::DELAYED;
            PRESSED "pressed": Ty::Bool;
            HOVERED "hovered": Ty::Bool, flag::READONLY;
            HANDLE_W "implicitHandleWidth": Ty::Real, flag::READONLY;
            HANDLE_H "implicitHandleHeight": Ty::Real, flag::READONLY;
        }
        signals {
            MOVED "moved";
        }
        methods {
            "increase()" => |o, _| {
                node_step(o, 1.);
                done()
            };
            "decrease()" => |o, _| {
                node_step(o, -1.);
                done()
            };
        }
    }
}

pub(crate) fn node_step(n: &Obj, d: f64) {
    if let Some(o) = n.parent() {
        let step = o.num(range::STEP);
        n.set(node::VALUE, n.num(node::VALUE) + d * if step == 0. { 0.1 } else { step })
    }
}
/// `o` is a slider, a dial or a node of a range slider.
pub(crate) fn hold(o: &Obj) -> &Hold {
    if o.is_class(&NODE) { &o.state::<Node>().unwrap().0 } else { &o.state::<Single>().unwrap().hold }
}
pub(crate) fn angle(o: &Obj, position: f64) -> f64 {
    let start = o.num(dial::START);
    start + (o.num(dial::END) - start) * position
}
#[derive(Default)]
struct Pair(Cell<bool>);
#[derive(Default)]
struct Node(Hold);
fn pair(o: &Obj, x: f64, y: f64) {
    let state = o.state::<Pair>().unwrap();
    if state.0.replace(true) {
        return;
    }
    let y = clamp(o, y);
    let x = clamp(o, x);
    let crossed = o.flag(range::CROSS) && position(o, x) > position(o, y);
    let x = if !crossed && position(o, x) > position(o, y) { y } else { x };
    let (first, second) = if crossed { (y, x) } else { (x, y) };
    o.set_together(&[
        (range::CROSSED, crossed.into()),
        (range::FIRST_VALUE, first.into()),
        (range::SECOND_VALUE, second.into()),
    ]);
    let v = o.num(range::ORIENTATION) == 2.;
    o.set(range::VERTICAL, v);
    o.set(range::HORIZONTAL, !v);
    for (s, value) in [(range::FIRST, x), (range::SECOND, y)] {
        let n = o.group(s).unwrap();
        let p = position(o, value);
        n.set_together(&[
            (node::VALUE, value.into()),
            (node::POSITION, p.into()),
            (node::VISUAL, visual(o, p, v).into()),
        ]);
    }
    state.0.set(false);
    place_handles(o);
    item::update(o)
}
fn sync(o: &Obj) {
    pair(o, o.group(range::FIRST).unwrap().num(node::VALUE), o.group(range::SECOND).unwrap().num(node::VALUE))
}
impl Native for Pair {
    fn begin(&self, o: &Obj) {
        o.group(range::SECOND).unwrap().set(node::VALUE, 1.)
    }
    fn complete(&self, o: &Obj) {
        sync(o);
        for half in [range::FIRST, range::SECOND] {
            make_handle(o, &o.group(half).unwrap())
        }
        place_handles(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == range::CROSS && !o.flag(s) && o.flag(range::CROSSED) {
            pair(o, o.num(range::FIRST_VALUE), o.num(range::SECOND_VALUE))
        } else if o.is_complete() && matches!(s, base::FROM | base::TO | c::MIRRORED | range::ORIENTATION) {
            sync(o)
        }
    }
}
const HANDLE_SIZE: f64 = 28.;
fn make_handle(o: &Obj, n: &Obj) {
    if n.obj(node::HANDLE).is_some() || o.state::<crate::Styled>().is_none() {
        return;
    }
    if !crate::parts::styled(o) {
        return crate::skin::make_handle(o, n);
    }
    let part = child(o, &PART);
    item::set_implicit_size(&part, HANDLE_SIZE, HANDLE_SIZE);
    n.set(node::HANDLE, part)
}
/// Those of the style. A document places its own.
pub(crate) fn place_handles(o: &Obj) {
    if !o.is_class(&RANGE) {
        return;
    }
    let vertical = o.flag(range::VERTICAL);
    for n in [range::FIRST, range::SECOND].into_iter().filter_map(|half| o.group(half)) {
        let Some(handle) = n.obj(node::HANDLE).filter(|h| h.is_class(&PART)) else { continue };
        let along = |start: Slot, length: Slot| o.num(start) + n.num(node::VISUAL) * (o.num(length) - HANDLE_SIZE);
        let across = |start: Slot, length: Slot| o.num(start) + (o.num(length) - HANDLE_SIZE) / 2.;
        let at = if vertical {
            Point::new(across(c::LEFT, c::AVAILABLE_W), along(c::TOP, c::AVAILABLE_H))
        } else {
            Point::new(along(c::LEFT, c::AVAILABLE_W), across(c::TOP, c::AVAILABLE_H))
        };
        item::set_position(&handle, at);
    }
}
impl Native for Node {
    fn make_default(&self, n: &Obj, s: Slot) {
        if s == node::HANDLE
            && let Some(o) = n.parent()
        {
            make_handle(&o, n)
        }
    }
    fn changed(&self, n: &Obj, s: Slot, _: &Value) {
        if s == node::HANDLE
            && let (Some(o), Some(handle)) = (n.parent(), n.obj(s))
        {
            sliding::handle_set(&o, n, &handle)
        }
        if s == node::VALUE
            && let Some(o) = n.parent()
            && o.is_complete()
        {
            let a = o.group(range::FIRST).unwrap();
            let b = o.group(range::SECOND).unwrap();
            let x = a.num(s);
            let y = b.num(s);
            if !o.flag(range::CROSS) && b == *n && position(&o, y) < position(&o, x) {
                pair(&o, x, x)
            } else {
                pair(&o, x, y)
            }
        }
    }
}

// Both spin controls use the same slot offsets for stepping and indicators.
macro_rules! spin_class {
    ($name:ident,$label:literal,$slots:ident,$ty:ident,$max:literal,$($extra:tt)*) => {
class! {
    pub $name $label: CONTROL, mod $slots {
        state: |_| Rc::new(Spin::default());
        props {
            FROM "from": Ty::$ty;
            TO "to": Ty::$ty => Def::Num($max);
            VALUE "value": Ty::$ty;
            STEP "stepSize": Ty::$ty => Def::Num(1.);
            EDITABLE "editable": Ty::Bool;
            VALIDATOR "validator": Ty::Object("");
            TEXT "textFromValue": Ty::Var, flag::COMPUTED;
            PARSE "valueFromText": Ty::Var, flag::COMPUTED;
            UP "up": Ty::Group(&INDICATOR), flag::READONLY;
            DOWN "down": Ty::Group(&INDICATOR), flag::READONLY;
            WRAP "wrap": Ty::Bool;
            DISPLAY "displayText": Ty::String, flag::READONLY;
            HINTS "inputMethodHints": Ty::Int => Def::Num(65536.);
            COMPOSING "inputMethodComposing": Ty::Bool, flag::READONLY;
            $($extra)*
        }
        signals {
            MODIFIED "valueModified";
        }
        methods {
            "increase" => |o, _| {
                spin_step(o, 1.);
                done()
            };
            "decrease" => |o, _| {
                spin_step(o, -1.);
                done()
            };
        }
    }
}

    };
}
spin_class!(SPIN,"SpinBox",spin,Int,99.,LIVE "live": Ty::Bool;);
spin_class!(DOUBLE,"DoubleSpinBox",double,Real,99.99,DECIMALS "decimals": Ty::Int => Def::Num(2.););
pub(crate) fn is_spin(o: &Obj) -> bool {
    o.is_class(&SPIN) || o.is_class(&DOUBLE)
}
fn decimals(o: &Obj) -> usize {
    o.num(double::DECIMALS).clamp(0., 323.) as usize
}
fn rounded(o: &Obj, v: f64) -> f64 {
    if o.is_class(&DOUBLE) { format!("{:.*}", decimals(o), v).parse().unwrap_or(v) } else { v }
}
class! {
    pub INDICATOR "SpinButton", mod indicator {
        state: |_| Rc::new(SpinButton);
        props {
            PRESSED "pressed": Ty::Bool, flag::READONLY;
            INDICATOR "indicator": Ty::Object("Item");
            HOVERED "hovered": Ty::Bool, flag::READONLY;
            W "implicitIndicatorWidth": Ty::Real, flag::READONLY;
            H "implicitIndicatorHeight": Ty::Real, flag::READONLY;
        }
    }
}

struct SpinButton;
impl Native for SpinButton {
    fn make_default(&self, button: &Obj, s: Slot) {
        if s == indicator::INDICATOR
            && let Some(o) = button.parent()
        {
            let slot = if o.group(spin::UP).as_ref() == Some(button) { spin::UP } else { spin::DOWN };
            make_indicator(&o, slot, button)
        }
    }
    fn changed(&self, button: &Obj, s: Slot, _: &Value) {
        if s != indicator::INDICATOR {
            return;
        }
        let Some(part) = button.obj(s) else { return };
        let button = button.downgrade();
        item::watch(&part, move |part, change| {
            if matches!(change, item::Change::Geometry(_))
                && let Some(b) = button.upgrade().filter(|b| b.stored_obj(indicator::INDICATOR).as_ref() == Some(part))
                && let Some(o) = b.parent()
            {
                crate::control::refresh(&o)
            }
        });
    }
}
/// How wide the button is that the text stays clear of.
pub(crate) fn button_width(o: &Obj, up: bool) -> f64 {
    let button = o.group(if up { spin::UP } else { spin::DOWN }).unwrap();
    match button.stored_obj(indicator::INDICATOR) {
        Some(part) if !part.is_class(&PART) => part.num(i::WIDTH),
        None if o.is_complete() => 0.,
        _ => match crate::style::of(o) {
            crate::Style::Basic => 40.,
            crate::Style::Fusion => 16.,
            // As wide as it is high.
            crate::Style::Material => Some(o.num(i::HEIGHT)).filter(|h| *h > 0.).unwrap_or(56.),
        },
    }
}
fn make_indicator(o: &Obj, slot: Slot, button: &Obj) {
    if button.obj(indicator::INDICATOR).is_some() || o.state::<crate::Styled>().is_none() {
        return;
    }
    let part = child(o, &PART);
    if crate::parts::styled(o) {
        item::set_implicit_size(&part, 40., 40.);
    }
    // Those who wait for it find it in its place.
    crate::stepping::place_part(o, &part, slot);
    button.set(indicator::INDICATOR, part);
    crate::stepping::place(o)
}

#[derive(Default)]
pub(crate) struct Spin(pub crate::stepping::Hold, pub crate::editing::Typing, Functions);

/// What was given for `textFromValue` and `valueFromText`, and the object with the ones there are without.
#[derive(Default)]
struct Functions([std::cell::RefCell<Option<Value>>; 2], std::cell::OnceCell<Obj>);

class! {
    SPIN_FUNCTIONS "SpinBoxFunctions": dux_engine::builtin::QT_OBJECT, mod spin_functions {
        methods {
            "textFromValue" => |f, a| {
                let Some(o) = f.parent() else { return done() };
                let value = a.first().unwrap_or(&Value::Undefined);
                // Qt's box writes its value with `decimals`, but this function of it does nothing.
                if o.is_class(&DOUBLE) {
                    return Ok(value.clone());
                }
                Ok(text_in(&o, value, a.get(1).unwrap_or(&Value::Undefined)).into())
            };
            "valueFromText" => |f, a| {
                let Some(o) = f.parent() else { return done() };
                value_in(&o, a.first().unwrap_or(&Value::Undefined), a.get(1).unwrap_or(&Value::Undefined))
            };
        }
    }
}

fn text_in(o: &Obj, value: &Value, locale: &Value) -> String {
    let decimals = if o.is_class(&DOUBLE) { decimals(o) } else { 0 };
    dux_engine::locale::number_text(o.engine(), locale, value, decimals)
}

pub(crate) fn value_in(o: &Obj, text: &Value, locale: &Value) -> Result<Value, dux_engine::Error> {
    dux_engine::locale::read_number(o.engine(), locale, text)
}

/// The function that was given for one of the two.
pub(crate) fn own_function(o: &Obj, s: Slot) -> Option<Value> {
    let f = o.state::<Spin>()?.2.0[s - spin::TEXT].borrow().clone();
    f.filter(|f| matches!(f, Value::Js(_)))
}

pub(crate) fn spin_step(o: &Obj, d: f64) {
    let (a, b) = limits(o);
    let v = o.num(spin::VALUE);
    let delta = if b < a { -d } else { d } * o.num(spin::STEP);
    let mut next = v + delta;
    if o.flag(spin::WRAP) {
        if next > a.max(b) {
            next = a.min(b)
        } else if next < a.min(b) {
            next = a.max(b)
        }
    }
    o.set(spin::VALUE, next)
}
impl Spin {
    pub(crate) fn update(o: &Obj) {
        let v = rounded(o, clamp(o, o.num(spin::VALUE)));
        if v != o.num(spin::VALUE) {
            // Which comes back here.
            return o.set(spin::VALUE, v);
        }
        crate::editing::limit(o);
        Self::show(o);
        crate::editing::update_own(o);
        for (slot, end) in [(spin::UP, spin::TO), (spin::DOWN, spin::FROM)] {
            let b = o.group(slot).unwrap();
            make_indicator(o, slot, &b);
            if let Some(part) = b.obj(indicator::INDICATOR) {
                part.set(i::ENABLED, o.flag(spin::WRAP) || v != o.num(end))
            }
        }
    }
    /// To another locale.
    pub(crate) fn moved(o: &Obj) {
        if o.is_complete() { Self::update(o) } else { Self::show(o) }
    }
    fn show(o: &Obj) {
        let (v, locale) = (o.num(spin::VALUE), o.get(c::LOCALE));
        let text = match own_function(o, spin::TEXT) {
            Some(f) => crate::call_or_warn(o, &f, &[v.into(), locale]).text(),
            None => text_in(o, &v.into(), &locale).into(),
        };
        o.set(spin::DISPLAY, text);
    }
}
impl Native for Spin {
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if !matches!(s, spin::TEXT | spin::PARSE) {
            return Value::Undefined;
        }
        own_function(o, s).unwrap_or_else(|| {
            let functions = self.2.1.get_or_init(|| crate::child(o, &SPIN_FUNCTIONS));
            let name = if s == spin::TEXT { "textFromValue" } else { "valueFromText" };
            let method = functions.ty().member(dux_engine::Atom::new(name));
            method.map(|m| o.engine().js().member_function(functions, m)).unwrap_or_default()
        })
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if matches!(s, spin::TEXT | spin::PARSE) {
            if !o.engine().js().is_function(&v) {
                let name = if s == spin::TEXT { "textFromValue" } else { "valueFromText" };
                o.warn(&format!("{name} must be a callable function"));
                return None;
            }
            self.2.0[s - spin::TEXT].replace(Some(v.clone()));
        }
        if o.is_class(&DOUBLE) && s == double::DECIMALS {
            return Some(v.number().clamp(0., 323.).into());
        }
        if s == spin::VALUE {
            Some(rounded(o, if o.is_complete() { clamp(o, v.number()) } else { v.number() }).into())
        } else {
            Some(v)
        }
    }
    fn begin(&self, o: &Obj) {
        if o.state::<crate::Styled>().is_none() {
            return;
        }
        // A padding may depend on their size, so that reading them makes them.
        for slot in [spin::UP, spin::DOWN] {
            let button = o.group(slot).unwrap();
            let (me, of) = (o.downgrade(), button.downgrade());
            button.delay(indicator::INDICATOR, move || {
                if let (Some(o), Some(button)) = (me.upgrade(), of.upgrade()) {
                    make_indicator(&o, slot, &button)
                }
            });
        }
    }
    fn complete(&self, o: &Obj) {
        Self::update(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == spin::VALUE && !o.is_complete() {
            Self::show(o)
        }
        if o.is_complete()
            && (matches!(s, spin::VALUE | spin::FROM | spin::TO | spin::WRAP)
                || o.is_class(&DOUBLE) && s == double::DECIMALS)
        {
            Self::update(o)
        }
        if o.is_complete() && s == spin::EDITABLE {
            crate::control::renew_field(o)
        }
        if o.is_complete() && matches!(s, spin::VALIDATOR | spin::HINTS) {
            crate::editing::update_own(o)
        }
    }
}
pub(crate) fn paint(o: &Obj, list: &mut DisplayList) {
    let (w, h) = (o.num(i::WIDTH), o.num(i::HEIGHT));
    if o.is_class(&VALUE) || o.is_class(&RANGE) {
        let pair = o.is_class(&RANGE);
        let vertical = if pair { o.flag(range::VERTICAL) } else { o.is_class(&SLIDER) && o.flag(slider::VERTICAL) };
        let track = |a: f64, b: f64| {
            if vertical {
                Rect::new(w / 2. - 2., a * h, 4., (b - a) * h)
            } else {
                Rect::new(a * w, h / 2. - 2., (b - a) * w, 4.)
            }
        };
        // The groove of a ProgressBar is its background, and the rest its content. A document can replace either.
        let is_bar = o.is_class(&PROGRESS);
        if !is_bar || crate::control::basic(o, c::BACKGROUND) {
            rect(list, track(0., 1.), 2., 0xdddddd);
        }
        if is_bar && (w <= 0. || h <= 0. || !crate::control::basic(o, c::CONTENT)) {
            return;
        }
        if is_bar && o.flag(progress::INDETERMINATE) {
            for x in blocks(w, o.state::<Single>().unwrap().busy.elapsed(o)) {
                let (a, b) = (x.max(0.), (x + 16.).min(w));
                if a < b {
                    let x = if o.flag(c::MIRRORED) { w - b } else { a };
                    rect(list, Rect::new(x, h / 2. - 2., b - a, 4.), 2., 0x0066cc)
                }
            }
            return;
        }
        let (a, b) = if pair {
            let middle = |half: Slot| {
                let n = o.group(half).unwrap();
                let Some(handle) = n.obj(node::HANDLE) else { return n.num(node::VISUAL) };
                let r = item::geometry(&handle);
                if vertical { (r.y + r.h / 2.) / h.max(1.) } else { (r.x + r.w / 2.) / w.max(1.) }
            };
            (middle(range::FIRST), middle(range::SECOND))
        } else {
            (if vertical || o.flag(c::MIRRORED) { 1. } else { 0. }, o.num(value::VISUAL))
        };
        rect(list, track(a.min(b), a.max(b)), 2., 0x0066cc);
        let handle = |p: f64| {
            if vertical {
                Rect::new(w / 2. - 8., p * (h - 16.), 16., 16.)
            } else {
                Rect::new(p * (w - 16.), h / 2. - 8., 16., 16.)
            }
        };
        if pair {
            for half in [range::FIRST, range::SECOND] {
                let part = o.group(half).and_then(|n| n.obj(node::HANDLE)).filter(|h| h.is_class(&PART));
                if let Some(part) = part {
                    let r = item::geometry(&part);
                    rect(list, Rect::new(r.x + r.w / 2. - 8., r.y + r.h / 2. - 8., 16., 16.), 8., 0x666666)
                }
            }
        }
        if o.is_class(&SLIDER) && (o.obj(slider::HANDLE).is_none() || crate::control::basic(o, slider::HANDLE)) {
            rect(list, handle(b), 8., 0x666666)
        }
    }
}
