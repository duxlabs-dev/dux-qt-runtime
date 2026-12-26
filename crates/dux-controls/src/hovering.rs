//! `hoverEnabled`, which a control has from the one around it unless it's set, and in the end from the desktop.
use crate::{
    control::{self, CONTROL, c},
    fields::{self, AREA, LINE, area, line},
};
use dux_engine::{Obj, Slot, qt_api};
use dux_quick::{item, scene};
use std::cell::Cell;

#[derive(Default)]
pub(crate) struct Hovering {
    set: Cell<bool>,
    inheriting: Cell<bool>,
}

fn enabled_slot(o: &Obj) -> Option<Slot> {
    if o.is_class(&CONTROL) {
        Some(c::HOVER_ENABLED)
    } else if o.is_class(&LINE) {
        Some(line::HOVER_ENABLED)
    } else if o.is_class(&AREA) {
        Some(area::HOVER_ENABLED)
    } else {
        None
    }
}

fn state(o: &Obj) -> &Hovering {
    control::hovering(o).or_else(|| fields::hovering(o)).expect("only controls and fields inherit hovering")
}

/// Before a write of `hoverEnabled`.
pub(crate) fn written(o: &Obj) {
    let s = state(o);
    s.set.set(!s.inheriting.get());
}

pub(crate) fn reset(o: &Obj) {
    state(o).set.set(false);
    inherit(o);
}

pub(crate) fn changed(o: &Obj, slot: Slot) {
    scene::set_hovers(o, o.flag(slot));
    spread(o);
}

/// Once complete, and in another place.
pub(crate) fn inherit(o: &Obj) {
    let (Some(slot), s) = (enabled_slot(o), state(o)) else { return };
    if s.set.get() {
        return;
    }
    let on = around(o);
    if on == o.flag(slot) {
        return;
    }
    s.inheriting.set(true);
    o.set(slot, on);
    s.inheriting.set(false);
}

fn around(o: &Obj) -> bool {
    let mut at = item::parent_item(o);
    while let Some(p) = at {
        if let Some(slot) = enabled_slot(&p)
            && state(&p).set.get()
        {
            return p.flag(slot);
        }
        at = item::parent_item(&p);
    }
    qt_api::style_hints(o.engine()).flag(qt_api::hints::HOVER)
}

fn spread(o: &Obj) {
    for child in item::children(o) {
        if enabled_slot(&child).is_some() { inherit(&child) } else { spread(&child) }
    }
}
