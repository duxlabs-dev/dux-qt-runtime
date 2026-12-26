//! Indicators and handles can be supplied by QML. Only the style's own
//! delegates get automatic positions.
use crate::{
    buttons::{ABSTRACT, CHECK, RADIO, SWITCH, b},
    combo::{COMBO, cb},
    control::{PANE, PART, basic, c},
    ranges::{SLIDER, indicator, is_spin, slider, spin, value},
};
use dux_engine::{Obj, Slot};
use dux_quick::item::{self, item as i};
use dux_scene::Point;

pub fn styled(o: &Obj) -> bool {
    o.state::<crate::Styled>().is_some() && crate::style::of(o) == crate::Style::Basic
}
pub fn checkable(o: &Obj) -> bool {
    o.is_class(&CHECK) || o.is_class(&RADIO) || o.is_class(&SWITCH)
}
pub fn slots(o: &Obj) -> Option<(Slot, Slot)> {
    if o.is_class(&ABSTRACT) {
        Some((b::INDICATOR, b::INDICATOR_W))
    } else if o.is_class(&COMBO) {
        Some((cb::INDICATOR, cb::IND_W))
    } else if o.is_class(&SLIDER) {
        Some((slider::HANDLE, slider::HANDLE_W))
    } else {
        None
    }
}
/// What the indicator takes beside the label, and the height it would like.
pub fn beside_label(o: &Obj) -> (f64, f64) {
    let part = o.obj(b::INDICATOR);
    let counts = checkable(o) || o.flag(b::CHECKABLE) && o.is_class(&crate::popup::MENU_ITEM);
    let room = part.as_ref().filter(|_| counts).map_or(0., |p| p.num(i::WIDTH) + o.num(c::SPACING));
    // The style's own one is empty where it can't be checked.
    let height = part.filter(|_| counts || !basic(o, b::INDICATOR)).map_or(0., |p| p.num(i::IMPLICIT_HEIGHT));
    (room, height)
}
/// Whether the indicator is in the middle, as there's no text it could be beside.
pub fn is_alone(o: &Obj) -> bool {
    let row = crate::style::delegate(o);
    let can_be = !row || o.is_class(&SWITCH) || crate::style::of(o) == crate::Style::Material;
    can_be && o.string(b::TEXT).is_empty()
}
/// Qt makes these parts when a control is complete, after its children. A pane whose content item has children made
/// that one for them.
pub fn order(o: &Obj) {
    if o.state::<crate::Styled>().is_none() {
        return;
    }
    let content = o.obj(c::CONTENT);
    let first = content.as_ref().is_some_and(|c| o.is_class(&PANE) && !item::children(c).is_empty());
    let (indicator, background) = (slots(o).and_then(|(slot, _)| o.obj(slot)), o.obj(c::BACKGROUND));
    let steps = |slot| o.obj(slot).and_then(|b| b.obj(indicator::INDICATOR));
    let parts = if is_spin(o) {
        [content, steps(spin::UP), steps(spin::DOWN), background]
    } else if first {
        [indicator, content, background, None]
    } else {
        [indicator, background, content, None]
    };
    let parts: Vec<Obj> = parts.into_iter().flatten().collect();
    // Those of a document are where they belong.
    if parts.iter().any(|p| p.is_class(&PART)) {
        item::put_last(o, &parts);
    }
}
pub fn install(o: &Obj) {
    if crate::style::of(o) != crate::Style::Basic {
        return crate::skin::install(o);
    }
    let Some((slot, _)) = slots(o) else { return };
    if o.obj(slot).is_some() || !styled(o) {
        return;
    }
    let width = if o.is_class(&SWITCH) {
        56.
    } else if o.is_class(&COMBO) {
        40.
    } else if checkable(o) || o.is_class(&SLIDER) || o.is_class(&crate::popup::MENU_ITEM) {
        28.
    } else {
        return;
    };
    let part = crate::child(o, &PART);
    item::set_implicit_size(&part, width, 28.);
    o.set(slot, part)
}
pub fn update(o: &Obj) {
    crate::stepping::place(o);
    crate::ranges::place_handles(o);
    let Some((slot, hint)) = slots(o) else { return };
    let part = o.obj(slot);
    o.set(hint, part.as_ref().map_or(0., |p| p.num(i::IMPLICIT_WIDTH)));
    o.set(hint + 1, part.as_ref().map_or(0., |p| p.num(i::IMPLICIT_HEIGHT)));
    let Some(part) = part else { return };
    if !basic(o, slot) {
        return;
    }
    let w = o.num(i::WIDTH) - part.num(i::WIDTH);
    let h = o.num(i::HEIGHT) - part.num(i::HEIGHT);
    let mirrored = o.flag(c::MIRRORED);
    let (x, y) = if o.is_class(&SLIDER) {
        let pos = o.num(value::VISUAL);
        if o.flag(slider::VERTICAL) {
            (w / 2., o.num(c::TOP) + pos * (o.num(c::AVAILABLE_H) - part.num(i::HEIGHT)))
        } else {
            (o.num(c::LEFT) + pos * (o.num(c::AVAILABLE_W) - part.num(i::WIDTH)), h / 2.)
        }
    } else if o.is_class(&COMBO) {
        (if mirrored { 0. } else { w }, h / 2.)
    } else if is_alone(o) {
        (w / 2., h / 2.)
    } else {
        let left = mirrored == (crate::style::delegate(o) && !o.is_class(&crate::popup::MENU_ITEM));
        (if !left { w - o.num(c::RIGHT) } else { o.num(c::LEFT) }, h / 2.)
    };
    item::set_position(&part, Point::new(x, y));
}
