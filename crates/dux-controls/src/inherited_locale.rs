//! `locale`: a control without one of its own has that of the nearest control around it, then the window's, and in the
//! end the system's. A popup is only in its window.
use std::cell::RefCell;

use dux_engine::{Obj, Slot, Value, WeakObj, locale};
use dux_quick::{item, window::window as w};

use crate::{
    application::{self, APPLICATION, app},
    control::{self, CONTROL, c},
    inherited_font::window,
    popup::POPUP,
    ranges,
};

#[derive(Default)]
pub(crate) struct Kept {
    own: RefCell<Option<Value>>,
    /// What it last had, for whoever listens. None is the system's.
    told: RefCell<Option<Value>>,
}

/// The popups that found a window, which tells them of its locale.
#[derive(Default)]
struct Popups(RefCell<Vec<WeakObj>>);

fn kept(o: &Obj) -> Option<(&Kept, Slot)> {
    if o.is_class(&CONTROL) {
        Some((control::locale(o)?, c::LOCALE))
    } else if o.is_class(&APPLICATION) {
        Some((application::locale(o)?, app::LOCALE))
    } else {
        None
    }
}

fn own(o: &Obj) -> Option<Value> {
    kept(o)?.0.own.borrow().clone()
}

fn name(o: &Obj, locale: &Option<Value>) -> String {
    match locale {
        Some(Value::Js(r)) => o.engine().js().get(r, "name").to_string(),
        _ => locale::system(),
    }
}

/// None for the system's.
pub(crate) fn of(o: &Obj) -> Option<Value> {
    if o.is_class(&APPLICATION) {
        return own(o);
    }
    let mut at = o.clone();
    let window = loop {
        if let Some(found) = own(&at) {
            return Some(found);
        }
        if at.is_class(&POPUP) {
            return kept(&at)?.0.told.borrow().clone();
        }
        let Some(p) = item::parent_item(&at) else { break dux_quick::scene::of(&at).and_then(|s| s.owner()) };
        at = p;
    };
    own(&window?)
}

pub(crate) fn read(o: &Obj) -> Value {
    of(o).unwrap_or_else(|| {
        let e = o.engine();
        let made = e.global("Qt").and_then(|q| q.as_object()).and_then(|q| e.invoke(&q, "locale", &[]));
        made.and_then(Result::ok).unwrap_or_default()
    })
}

/// On a write, or with None on a reset.
pub(crate) fn write(o: &Obj, v: Option<Value>) {
    let is_locale = |v: &Value| matches!(v, Value::Js(r) if locale::is(o.engine(), r));
    let Some((kept, _)) = kept(o) else { return };
    if v.as_ref().is_none_or(is_locale) {
        let reset = v.is_none();
        kept.own.replace(v);
        // Until its window has another one, a popup is left with the system's.
        if reset && o.is_class(&POPUP) { receive(o, &None) } else { update(o) }
    }
}

/// It may have another one, and with it all that is in it.
pub(crate) fn update(o: &Obj) {
    if o.is_class(&POPUP) {
        receive(o, &own(o).or_else(|| own(&window(o)?)))
    } else if kept(o).is_some() {
        receive(o, &of(o))
    } else {
        spread(o)
    }
}

pub(crate) fn window_came(popup: &Obj) {
    let all = popup.engine().provided_or(Popups::default);
    let mut all = all.0.borrow_mut();
    all.retain(|p| p.upgrade().is_some_and(|p| !p.is_destroyed()));
    if !all.iter().any(|p| p.is(popup)) {
        all.push(popup.downgrade())
    }
    drop(all);
    update(popup)
}

fn receive(o: &Obj, now: &Option<Value>) {
    let Some((kept, slot)) = kept(o) else { return spread(o) };
    // The system's and the one of the same name are two, as in Qt.
    let same = |told: &Option<Value>| now.is_some() == told.is_some() && name(o, now) == name(o, told);
    if same(&kept.told.borrow()) {
        return;
    }
    kept.told.replace(now.clone());
    let is_popup = o.is_class(&POPUP);
    if is_popup {
        o.announce(slot)
    }
    if o.is_class(&APPLICATION) {
        if let Some(content) = o.obj(w::CONTENT_ITEM) {
            spread(&content)
        }
        let all: Vec<_> =
            o.engine().provided_or(Popups::default).0.borrow().iter().filter_map(WeakObj::upgrade).collect();
        for popup in all {
            if !popup.is_destroyed() && own(&popup).is_none() && window(&popup).as_ref() == Some(o) {
                receive(&popup, now)
            }
        }
    } else {
        spread(o)
    }
    if ranges::is_spin(o) {
        ranges::Spin::moved(o)
    }
    if !is_popup {
        o.announce(slot)
    }
}

fn spread(o: &Obj) {
    if item::has_fonts(o) {
        for child in item::present_children(o) {
            if own(&child).is_none() {
                receive(&child, &of(&child))
            }
        }
    }
}
