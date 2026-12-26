//! `font`: what a control isn't given of it comes from the ones around it, then from the window, and in the end from
//! the style. A popup is only in its window.
use crate::{
    application::{APPLICATION, app},
    control::{CONTROL, c},
    fields::{AREA, LABEL, LINE},
    popup::{self, POPUP},
    style,
};
use dux_engine::{Engine, Font, Obj, SigId, Slot, Value, valuetype::base_font};
use dux_quick::{
    field::field as f,
    item::{self, FontsMoved},
    scene,
    text::text,
    window::window as w,
};
use std::rc::Rc;

pub(crate) fn register(e: &Engine) {
    // A control hears of its own place itself.
    e.provide(Rc::new(FontsMoved(|o| {
        if slot(o).is_none() {
            spread(o)
        }
        if !o.is_class(&CONTROL) {
            crate::inherited_locale::update(o)
        }
    })))
}

fn slot(o: &Obj) -> Option<Slot> {
    if o.is_class(&CONTROL) {
        Some(c::FONT)
    } else if o.is_class(&LABEL) {
        Some(text::FONT)
    } else if o.is_class(&LINE) || o.is_class(&AREA) {
        Some(f::FONT)
    } else {
        None
    }
}

/// On a write of `font`: the value to store.
pub(crate) fn filter(o: &Obj, s: Slot, v: Value) -> Option<Value> {
    let Value::Font(own) = &v else { return Some(v) };
    let all = resolve(o, own);
    if let Value::Font(old) = o.stored_value(s)
        && old == all
        && old.given != all.given
    {
        o.set_quiet(s, Value::Font(all));
        return None;
    }
    Some(Value::Font(all))
}

/// Once complete, and in another place. Whether it changed.
pub(crate) fn inherit(o: &Obj) -> bool {
    let Some(slot) = slot(o) else { return false };
    let Value::Font(now) = o.get(slot) else { return false };
    let all = resolve(o, &now);
    if all == now {
        return false;
    }
    o.set(slot, Value::Font(all));
    true
}

pub(crate) fn changed(o: &Obj) {
    spread(o)
}

/// As [`changed`], for a window.
pub(crate) fn window_changed(o: &Obj) {
    if let Some(content) = o.obj(w::CONTENT_ITEM) {
        spread(&content)
    }
}

/// A popup is in another window, which tells it of its font.
pub(crate) fn window_came(o: &Obj) {
    if let Some(window) = window(o).filter(|w| w.is_class(&APPLICATION)) {
        let popup = o.downgrade();
        window.on(SigId::changed(app::FONT), move |_, _| {
            if let Some(o) = popup.upgrade().filter(|o| !o.is_destroyed()) {
                placed(&o)
            }
        });
    }
    placed(o);
    crate::inherited_locale::window_came(o)
}

/// `o` is in another place, with all that is in it.
pub(crate) fn placed(o: &Obj) {
    if !inherit(o) {
        spread(o)
    }
}

fn spread(o: &Obj) {
    if item::has_fonts(o) {
        item::present_children(o).iter().for_each(placed)
    }
}

/// A submenu that never opened has only the menu it is in.
pub(crate) fn window(popup: &Obj) -> Option<Obj> {
    let owner = || popup.obj(popup::popup::PARENT);
    let menu = || std::iter::successors(owner(), item::parent_item).find(|p| p.is_class(&POPUP));
    popup::window(popup).or_else(|| window(&menu()?))
}

fn resolve(o: &Obj, own: &Rc<Font>) -> Rc<Font> {
    let start = style::font(o).unwrap_or_else(base_font);
    let mut have = own.given;
    let mut all = None;
    let mut take = |from: &Font| {
        let parts = from.given & !have;
        if parts != 0 {
            all.get_or_insert_with(|| Font::clone(&start)).take(from, parts);
            have |= parts;
        }
    };
    if !o.is_class(&APPLICATION) {
        around(o, &mut take)
    }
    if all.is_none() && own.given == 0 {
        return start;
    }
    let mut all = all.unwrap_or_else(|| Font::clone(&start));
    all.take(own, own.given);
    all.given = own.given;
    Rc::new(all)
}

/// Shows the fonts around `o`, from the inside.
fn around(o: &Obj, take: &mut impl FnMut(&Font)) {
    let mut show = |o: &Obj, slot: Slot| {
        if let Value::Font(font) = o.get(slot) {
            take(&font)
        }
    };
    let mut at = o.clone();
    let window = loop {
        if at.is_class(&POPUP) {
            break window(&at);
        }
        let Some(p) = item::parent_item(&at) else { break scene::of(&at).and_then(|s| s.owner()) };
        if let Some(slot) = slot(&p) {
            show(&p, slot)
        }
        at = p;
    };
    if let Some(window) = window.filter(|w| w.is_class(&APPLICATION)) {
        show(&window, app::FONT)
    }
}
