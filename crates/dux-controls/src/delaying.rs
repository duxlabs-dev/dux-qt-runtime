//! The progress of a `DelayButton`: it fills while the button is held and drains when that ends too early.
use crate::buttons::{Button, b, delay};
use dux_engine::{Obj, Value};
use dux_quick::{
    animation::{NUMBER_ANIMATION, property},
    view_transition::{TRANSITION, transition},
};

fn button(o: &Obj) -> &Button {
    o.state().unwrap()
}

pub(crate) fn complete(o: &Obj) {
    if o.state::<crate::Styled>().is_none() || o.obj(delay::TRANSITION).is_some() {
        return;
    }
    let t = crate::child(o, &TRANSITION);
    if let Value::List(all) = t.get(transition::ANIMATIONS) {
        all.edit(|v| v.push(crate::child(&t, &NUMBER_ANIMATION)));
    }
    o.set(delay::TRANSITION, t.clone());
    button(o).default_drive.replace(t.downgrade());
}

pub(crate) fn pressed(o: &Obj, on: bool) {
    if o.flag(b::CHECKED) {
        return;
    }
    let weak = o.downgrade();
    let finished = move || {
        if on && let Some(o) = weak.upgrade() {
            o.emit(delay::ACTIVATED, &[]);
        }
    };
    let to = Value::from(i32::from(on));
    let Some(t) = o.obj(delay::TRANSITION) else {
        o.set(delay::PROGRESS, to);
        return finished();
    };
    if button(o).default_drive.borrow().upgrade().as_ref() == Some(&t)
        && let Value::List(all) = t.get(transition::ANIMATIONS)
        && let Some(a) = all.get(0)
    {
        let progress = o.num(delay::PROGRESS);
        let part = if on { 1. - progress } else { 0.3 * progress };
        a.set(property::DURATION, (o.num(delay::DELAY) * part).round());
    }
    button(o).drive.start(&t, o, delay::PROGRESS, to, finished);
}

pub(crate) fn checked(o: &Obj, on: bool) {
    button(o).drive.stop();
    o.set(delay::PROGRESS, i32::from(on));
}
