//! The buttons of a spin box and the keys that act for them.
use crate::{
    Style,
    control::{PART, c},
    ranges::{DOUBLE, indicator, is_spin, spin, spin_step},
};
use dux_engine::{Obj, Slot};
use dux_quick::item::{self, item as i};
use dux_scene::{Point, Rect, TouchPhase};
use std::cell::Cell;
use std::time::Duration;

const REPEAT_DELAY: Duration = Duration::from_millis(300);
const REPEAT_INTERVAL: Duration = Duration::from_millis(100);
const STEPS: [(Slot, f64); 2] = [(spin::UP, 1.), (spin::DOWN, -1.)];

#[derive(Default)]
pub(crate) struct Hold {
    timer: Cell<Option<u64>>,
    repeated: Cell<bool>,
}

fn hold(o: &Obj) -> &Hold {
    &o.state::<crate::ranges::Spin>().unwrap().0
}

fn stop(o: &Obj) {
    if let Some(id) = hold(o).timer.take() {
        o.engine().cancel(id);
    }
}

fn repeat(o: &Obj, after: Duration, by: f64) {
    let weak = o.downgrade();
    let id = o.engine().after(after, move || {
        let Some(o) = weak.upgrade() else { return };
        hold(&o).timer.take();
        hold(&o).repeated.set(true);
        modify(&o, by, || ());
        if hold(&o).timer.get().is_none() && STEPS.iter().any(|(slot, _)| is_pressed(&o, *slot)) {
            repeat(&o, REPEAT_INTERVAL, by);
        }
    });
    hold(o).timer.set(Some(id));
}

fn is_pressed(o: &Obj, slot: Slot) -> bool {
    o.group(slot).is_some_and(|p| p.flag(indicator::PRESSED))
}

fn set_pressed(o: &Obj, slot: Slot, on: bool) {
    if let Some(p) = o.group(slot) {
        p.set(indicator::PRESSED, on);
    }
}

fn enabled_indicator(o: &Obj, slot: Slot) -> Option<Obj> {
    o.group(slot)?.obj(indicator::INDICATOR).filter(|i| i.flag(i::ENABLED))
}

/// A step by the user. `between` runs after the value has changed and before the box tells who changed it.
fn modify(o: &Obj, by: f64, between: impl FnOnce()) {
    let before = o.num(spin::VALUE);
    spin_step(o, by);
    between();
    if o.num(spin::VALUE) != before {
        o.emit(spin::MODIFIED, &[]);
    }
}

pub(crate) fn typing(o: &Obj) -> &crate::editing::Typing {
    &o.state::<crate::ranges::Spin>().unwrap().1
}

fn value_of(o: &Obj, text: &str) -> f64 {
    let locale = o.get(c::LOCALE);
    let read = match crate::ranges::own_function(o, spin::PARSE) {
        Some(f) => crate::call_or_warn(o, &f, &[text.into(), locale]).number(),
        _ => crate::ranges::value_in(o, &text.into(), &locale).unwrap_or_default().number(),
    };
    if read.is_nan() { 0. } else { read }
}

pub(crate) fn typed(o: &Obj, text: &str) {
    o.set(spin::DISPLAY, text);
    if !o.is_class(&DOUBLE) && o.flag(spin::LIVE) {
        o.set(spin::VALUE, value_of(o, text));
    }
}

/// What was typed becomes the value, with Return or when the box is left.
pub(crate) fn commit(o: &Obj, text: &str) {
    let before = o.num(spin::VALUE);
    let value = value_of(o, text);
    if value == before {
        return crate::ranges::Spin::update(o);
    }
    o.set(spin::VALUE, value);
    if o.num(spin::VALUE) != before {
        o.emit(spin::MODIFIED, &[]);
    } else {
        crate::ranges::Spin::update(o);
    }
}

/// `turned` notches. Less than one is too little for whole numbers.
pub(crate) fn wheel(o: &Obj, turned: f64) {
    let by = if o.is_class(&DOUBLE) { turned } else { turned.trunc() };
    if by != 0. {
        modify(o, by, || ());
    }
}

pub(crate) fn key(o: &Obj, up: bool, pressed: bool) -> bool {
    let (slot, by) = STEPS[usize::from(!up)];
    if !pressed {
        set_pressed(o, slot, false);
        return false;
    }
    if enabled_indicator(o, slot).is_none() {
        return false;
    }
    set_pressed(o, slot, true);
    modify(o, by, || ());
    true
}

pub(crate) fn pointer(o: &Obj, pos: Point, phase: TouchPhase) {
    let under = |slot: Slot| {
        enabled_indicator(o, slot).is_some_and(|i| {
            let r = item::geometry(&i);
            item::contains(&i, Point::new(pos.x - r.x, pos.y - r.y))
        })
    };
    match phase {
        TouchPhase::Begin => {
            hold(o).repeated.set(false);
            let Some((slot, by)) = STEPS.into_iter().find(|(slot, _)| under(*slot)) else { return };
            set_pressed(o, slot, true);
            repeat(o, REPEAT_DELAY + REPEAT_INTERVAL, by);
        }
        TouchPhase::Update => {
            for (slot, _) in STEPS {
                set_pressed(o, slot, under(slot));
            }
            if !STEPS.iter().any(|(slot, _)| is_pressed(o, *slot)) {
                stop(o);
                hold(o).repeated.set(false);
            }
        }
        TouchPhase::End => {
            stop(o);
            let repeated = hold(o).repeated.take();
            for (slot, by) in STEPS.into_iter().filter(|(slot, _)| is_pressed(o, *slot)) {
                if repeated {
                    set_pressed(o, slot, false);
                } else {
                    modify(o, by, || set_pressed(o, slot, false));
                }
            }
        }
        TouchPhase::Cancel => {
            stop(o);
            STEPS.iter().for_each(|(slot, _)| set_pressed(o, *slot, false));
        }
    }
}

/// The style's own buttons lie where it draws them.
pub(crate) fn place_part(o: &Obj, part: &Obj, slot: Slot) {
    if !part.is_class(&PART) {
        return;
    }
    let (w, h) = (o.num(i::WIDTH), o.num(i::HEIGHT));
    let mirrored = o.flag(c::MIRRORED);
    let up = slot == spin::UP;
    let rect = match crate::style::of(o) {
        Style::Fusion => Rect::new(if mirrored { 1. } else { w - 17. }, if up { 1. } else { h / 2. }, 16., h / 2. - 1.),
        style => {
            let width = if style == Style::Material { h } else { part.num(i::IMPLICIT_WIDTH) };
            Rect::new(if up != mirrored { w - width } else { 0. }, 0., width, h)
        }
    };
    item::set_geometry(part, rect);
}

pub(crate) fn place(o: &Obj) {
    if !is_spin(o) {
        return;
    }
    for (slot, _) in STEPS {
        let Some(group) = o.group(slot) else { continue };
        let Some(part) = group.obj(indicator::INDICATOR) else { continue };
        place_part(o, &part, slot);
        group.set(indicator::W, part.num(i::IMPLICIT_WIDTH));
        group.set(indicator::H, part.num(i::IMPLICIT_HEIGHT));
    }
}
