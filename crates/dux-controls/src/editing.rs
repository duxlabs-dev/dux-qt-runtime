//! Typing into a combo or spin box. The field is the content item, the style's or one the document gives.
use crate::{
    Connections, Style,
    combo::{self, COMBO, cb},
    control::c,
    fields::LINE,
    ranges::{DOUBLE, double, is_spin, spin},
    skin::palette,
    stepping,
};
use dux_engine::{Obj, SigId, Value};
use dux_quick::{
    field::{self, field as f},
    focus,
    item::item as i,
    text_input::{TEXT_INPUT, text_input as t},
    validator::{DOUBLE_VALIDATOR, INT_VALIDATOR, double as double_validator, int as int_validator},
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CENTERED: i32 = 4;
const ACROSS_MIDDLE: i32 = 128;

#[derive(Default)]
pub(crate) struct Typing {
    typed: Cell<bool>,
    /// Where the selection started before the change that is being told.
    from: Cell<f64>,
    own: RefCell<dux_engine::WeakObj>,
    /// The style's validator of a spin box, which follows its limits.
    validator: RefCell<dux_engine::WeakObj>,
    line: Connections,
}

fn typing(o: &Obj) -> &Typing {
    combo::typing(o).unwrap_or_else(|| stepping::typing(o))
}

pub(crate) fn is_editable(o: &Obj) -> bool {
    if o.is_class(&COMBO) { o.flag(cb::EDITABLE) } else { is_spin(o) && o.flag(spin::EDITABLE) }
}

pub(crate) fn field(o: &Obj) -> Option<Obj> {
    o.obj(c::CONTENT).filter(|f| f.is_class(&TEXT_INPUT))
}

fn own_field(o: &Obj) -> Option<Obj> {
    typing(o).own.borrow().upgrade()
}

pub(crate) fn is_own_field(o: &Obj) -> bool {
    let own = own_field(o);
    own.is_some() && o.obj(c::CONTENT) == own
}

pub(crate) fn make_field(o: &Obj) -> Obj {
    let field = crate::child(o, &LINE);
    typing(o).own.replace(field.downgrade());
    field.set(f::V_ALIGN, ACROSS_MIDDLE);
    if is_spin(o) {
        field.set(f::H_ALIGN, CENTERED);
        if o.obj(spin::VALIDATOR).is_none() {
            let class = if o.is_class(&DOUBLE) { &DOUBLE_VALIDATOR } else { &INT_VALIDATOR };
            let v = crate::child(o, class);
            typing(o).validator.replace(v.downgrade());
            limit(o);
            o.set(spin::VALIDATOR, v);
        }
    } else {
        let margin = match crate::style::of(o) {
            Style::Basic => 12.,
            Style::Fusion => 4.,
            Style::Material => 16.,
        };
        field.set(f::LEFT_PADDING, margin);
    }
    update_own(o);
    field
}

/// Gives the style's validator the limits and the locale of the box.
pub(crate) fn limit(o: &Obj) {
    let Some(v) = typing(o).validator.borrow().upgrade() else { return };
    let (from, to) = (o.num(spin::FROM), o.num(spin::TO));
    let locale = o.get(c::LOCALE);
    let locale = if let Value::Js(r) = &locale { o.engine().js().get(r, "name") } else { Value::Undefined };
    if o.is_class(&DOUBLE) {
        v.set(double_validator::BOTTOM, from.min(to));
        v.set(double_validator::TOP, from.max(to));
        v.set(double_validator::DECIMALS, o.num(double::DECIMALS));
        v.set(double_validator::LOCALE, locale);
    } else {
        v.set(int_validator::BOTTOM, from.min(to));
        v.set(int_validator::TOP, from.max(to));
        v.set(int_validator::LOCALE, locale);
    }
}

/// The style's field takes what it shows from the control.
pub(crate) fn update_own(o: &Obj) {
    let Some(field) = own_field(o) else { return };
    let editable = is_editable(o);
    let (text, validator, hints) = if is_spin(o) {
        (spin::DISPLAY, spin::VALIDATOR, spin::HINTS)
    } else {
        (if editable { cb::EDIT } else { cb::DISPLAY }, cb::VALIDATOR, cb::HINTS)
    };
    field.set(f::FONT, o.get(c::FONT));
    field.set(f::COLOR, Value::Color(palette(o, "text")));
    field.set(f::SELECTION_COLOR, Value::Color(palette(o, "highlight")));
    field.set(f::SELECTED_TEXT_COLOR, Value::Color(palette(o, "highlightedText")));
    field.set(f::HINTS, o.get(hints));
    field.set(t::VALIDATOR, o.get(validator));
    if is_spin(o) {
        field.set(f::READ_ONLY, !editable);
    } else {
        field.set(i::ENABLED, editable);
        field.set(f::READ_ONLY, o.flag(cb::DOWN));
    }
    field.set(f::TEXT, o.get(text));
}

/// Any text input that is the content item.
pub(crate) fn follow(o: &Obj) {
    let connections = &typing(o).line;
    connections.clear();
    let Some(line) = field(o) else { return };
    let on = |signal: SigId, act: fn(&Obj, &Obj)| {
        let weak = o.downgrade();
        connections.add(&line, signal, move |line, _| {
            if let Some(o) = weak.upgrade() {
                act(&o, line)
            }
        });
    };
    on(f::EDITED, |o, _| typing(o).typed.set(true));
    on(SigId::changed(f::TEXT), text_changed);
    for slot in [f::SELECTION_START, f::CURSOR_POSITION] {
        on(SigId::changed(slot), remember);
    }
    on(t::ACCEPTED, |o, line| {
        if !is_spin(o) && is_editable(o) {
            combo::accept(o, &line.string(f::TEXT));
            let end = line.string(f::TEXT).len();
            field::select(line, end, end);
        }
    });
    on(f::FINISHED, finished);
    on(SigId::changed(i::ACTIVE_FOCUS), |o, line| {
        if is_spin(o) && is_editable(o) && !line.flag(i::ACTIVE_FOCUS) {
            stepping::commit(o, &line.string(f::TEXT))
        }
    });
    on(SigId::changed(t::ACCEPTABLE), |o, line| {
        if !is_spin(o) {
            o.set(cb::VALID, line.get(t::ACCEPTABLE))
        }
    });
    remember(o, &line);
}

fn remember(o: &Obj, line: &Obj) {
    typing(o).from.set(line.num(f::SELECTION_START));
}

fn text_changed(o: &Obj, line: &Obj) {
    let typed = typing(o).typed.take();
    if !is_editable(o) {
        return;
    }
    let text = line.string(f::TEXT);
    if is_spin(o) {
        return stepping::typed(o, &text);
    }
    if typed && line.num(f::CURSOR_POSITION) > typing(o).from.get() {
        complete(o, line, &text);
    }
    o.set(cb::EDIT, line.get(f::TEXT));
}

/// Adds the rest of the first entry that starts so, selected.
fn complete(o: &Obj, line: &Obj, text: &Rc<str>) {
    let Some(entry) = combo::entry_starting_with(o, text) else { return };
    let rest: String = entry.chars().skip(text.chars().count()).collect();
    if rest.is_empty() {
        return;
    }
    let whole = format!("{text}{rest}");
    line.set(f::TEXT, whole.as_str());
    field::select(line, whole.len(), text.len());
}

fn finished(o: &Obj, line: &Obj) {
    if !is_spin(o) && is_editable(o) && !line.flag(i::ACTIVE_FOCUS) {
        combo::left(o, &line.string(f::TEXT));
    }
}

/// The keyboard goes to the field. A combo box gives it on only when a key brought it.
pub(crate) fn focused(o: &Obj, reason: u32) {
    let by_key = matches!(reason, focus::TAB | focus::BACKTAB | focus::SHORTCUT);
    if (is_spin(o) || o.is_class(&COMBO) && by_key)
        && is_editable(o)
        && let Some(line) = field(o)
    {
        focus::force(&line, reason);
    }
}
