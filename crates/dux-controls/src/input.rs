//! What a control does with keys, the pointer and the wheel.
use crate::{
    buttons::{self, ABSTRACT, CHECK_DELEGATE, DELEGATE, RADIO_DELEGATE, SWITCH_DELEGATE},
    combo::{self, COMBO, cb},
    control::{CONTROL, PANE, c},
    delegates::{TUMBLER, wheel},
    editing,
    navigation::{self, CONTAINER, SPLIT, STACK, SWIPE},
    popup::{self, BAR as MENU_BAR, BAR_ITEM, MENU_ITEM, POPUP},
    ranges::{self, DIAL, DOUBLE, RANGE, SLIDER, SPIN, range, slider, spin, value},
    scroll::{self, BAR, VIEW, bar},
    sliding, stepping,
};
use dux_engine::{Class, Obj};
use dux_quick::item::{self, item as i};
use dux_scene::{Button, KeyEvent, Modifiers, Point, TouchPhase};
pub(crate) const SPACE: u32 = 0x20;
pub(crate) const RETURN: u32 = 0x01000004;
pub(crate) const ENTER: u32 = 0x01000005;
const TAB: u32 = 0x01000001;
const BACKTAB: u32 = 0x01000002;
pub(crate) const HOME: u32 = 0x01000010;
pub(crate) const END: u32 = 0x01000011;
pub(crate) const LEFT: u32 = 0x01000012;
pub(crate) const UP: u32 = 0x01000013;
pub(crate) const RIGHT: u32 = 0x01000014;
pub(crate) const DOWN: u32 = 0x01000015;
pub(crate) const SELECT: u32 = 0x01010000;
pub(crate) const BACK: u32 = 0x01000061;
pub(crate) fn key(o: &Obj, k: &KeyEvent) -> bool {
    if !o.is_class(&CONTROL) || !o.flag(i::ENABLED) {
        return false;
    }
    if o.is_class(&COMBO) {
        return combo::key(o, k);
    }
    if o.is_class(&popup::MENU) && popup::menu_key(o, k) {
        return true;
    }
    if sliding::slides(o) {
        return sliding::key(o, k.key, k.pressed);
    }
    match k.key {
        SPACE | SELECT if o.is_class(&ABSTRACT) => {
            press_by_key(o, k);
            true
        }
        RETURN | ENTER if o.is_class(&MENU_ITEM) => {
            press_by_key(o, k);
            true
        }
        popup::ESCAPE if o.is_class(&POPUP) && popup::closes_on_escape(o) => {
            if k.pressed {
                popup::dismiss(o)
            }
            true
        }
        TAB | BACKTAB if k.pressed && o.is_class(&POPUP) => {
            focus::step(o, k.key == TAB && !k.modifiers.contains(Modifiers::SHIFT));
            true
        }
        RETURN | ENTER if k.pressed && ranges::is_spin(o) && editing::is_editable(o) => {
            if let Some(line) = editing::field(o) {
                stepping::commit(o, &line.string(dux_quick::field::field::TEXT))
            }
            false
        }
        UP | DOWN if ranges::is_spin(o) => stepping::key(o, k.key == UP, k.pressed),
        UP | DOWN if k.pressed && o.is_class(&TUMBLER) => {
            o.set(wheel::CURRENT, o.num(wheel::CURRENT) + if k.key == UP { -1. } else { 1. });
            false
        }
        LEFT | RIGHT if k.pressed && o.is_class(&SWIPE) && o.state::<crate::Styled>().is_some() => {
            navigation::advance(o, if (k.key == LEFT) != o.flag(c::MIRRORED) { -1 } else { 1 });
            true
        }
        LEFT | RIGHT if k.pressed && o.is_class(&popup::BOX) => {
            popup::box_key(o, (k.key == RIGHT) != o.flag(c::MIRRORED))
        }
        UP | DOWN | LEFT | RIGHT if k.pressed && o.is_class(&VIEW) => {
            scroll::view_key(o, matches!(k.key, UP | DOWN), matches!(k.key, DOWN | RIGHT))
        }
        popup::ESCAPE | UP | DOWN | LEFT | RIGHT if o.is_class(&MENU_BAR) => !k.pressed,
        _ => false,
    }
}
fn press_by_key(o: &Obj, k: &KeyEvent) {
    if k.repeat {
        return;
    }
    if k.pressed {
        buttons::begin(o, (o.num(i::WIDTH) / 2.).round(), (o.num(i::HEIGHT) / 2.).round(), false)
    } else {
        buttons::release(o, true)
    }
}
/// By the notches of a wheel.
fn adjust(o: &Obj, delta: f64) -> bool {
    if o.is_class(&SLIDER) {
        let prev = o.num(value::VALUE);
        ranges::step(o, delta);
        if o.num(value::VALUE) != prev && !o.is_class(&DIAL) {
            o.emit(slider::MOVED, &[])
        }
    } else if crate::ranges::is_spin(o) {
        stepping::wheel(o, delta)
    } else if o.is_class(&BAR) {
        scroll::step(o, -delta)
    } else if o.is_class(&COMBO) {
        combo::advance(o, -delta as i32)
    } else {
        return false;
    }
    true
}
/// `id` is 0 for the mouse.
fn pointer(o: &Obj, id: u64, pos: Point, phase: TouchPhase) -> bool {
    let inside = item::contains(o, pos) && phase != TouchPhase::Cancel;
    let start = phase == TouchPhase::Begin;
    let end = matches!(phase, TouchPhase::End | TouchPhase::Cancel);
    if start && !inside {
        return false;
    }
    if o.is_class(&ABSTRACT) {
        if phase == TouchPhase::Cancel {
            buttons::release(o, false);
        } else if start {
            buttons::begin(o, pos.x, pos.y, true)
        } else {
            return buttons::track(o, pos, inside, end);
        }
    } else if sliding::slides(o) {
        match phase {
            TouchPhase::Begin => sliding::press(o, id, pos),
            TouchPhase::Update => sliding::moved(o, id, pos),
            TouchPhase::End => sliding::released(o, id, pos),
            TouchPhase::Cancel => sliding::canceled(o),
        }
    } else if o.is_class(&BAR) && o.flag(bar::INTERACTIVE) {
        if !start && !o.flag(bar::PRESSED) {
            return false;
        }
        o.set(bar::PRESSED, !end);
        if phase != TouchPhase::Cancel {
            let pos = if o.flag(bar::VERT) {
                (pos.y - o.num(c::TOP)) / o.num(c::AVAILABLE_H).max(1.)
            } else {
                (pos.x - o.num(c::LEFT)) / o.num(c::AVAILABLE_W).max(1.)
            };
            scroll::drag(o, pos, start, end)
        }
    } else if crate::ranges::is_spin(o) {
        stepping::pointer(o, pos, phase)
    } else if o.is_class(&COMBO) {
        return combo::pointer(o, start, end, inside);
    } else {
        return false;
    }
    true
}

use dux_quick::{
    focus,
    pointer::{Hover, Phase, Pointer, Wheel},
    scene,
};

const NOTCH: f64 = 120.;

pub(crate) fn install(o: &Obj) {
    scene::set_input(o, &ControlInput);
    if o.is_class(&ABSTRACT)
        || o.is_class(&COMBO)
        || crate::ranges::is_spin(o)
        || sliding::slides(o)
        || o.is_class(&BAR)
    {
        scene::set_buttons(o, Button::LEFT.0);
    } else if o.is_class(&PANE) && !o.is_class(&CONTAINER) {
        scene::set_buttons(o, Button::ALL.0);
    }
    if o.is_class(&RANGE) {
        scene::set_touch(o, true);
    }
    let policy = focus_policy(o);
    if policy != 0 {
        o.set(i::FOCUS_POLICY, policy)
    }
    let is = |all: &[&'static Class]| all.iter().any(|c| o.is_class(c));
    if is(&[&PANE, &COMBO, &RANGE, &SPIN, &DOUBLE, &STACK]) && !is(&[&SPLIT]) {
        focus::set_scope(o)
    }
}

/// The buttons of lists and menu bars, which don't take the focus.
fn in_a_row(o: &Obj) -> bool {
    [&DELEGATE, &CHECK_DELEGATE, &RADIO_DELEGATE, &SWITCH_DELEGATE, &BAR_ITEM].iter().any(|c| o.is_class(c))
}

/// `Qt.FocusPolicy`, as each has it in Qt.
fn focus_policy(o: &Obj) -> u32 {
    let is = |all: &[&'static Class]| all.iter().any(|c| o.is_class(c));
    if in_a_row(o) {
        0
    } else if is(&[&COMBO]) {
        11
    } else if is(&[&DIAL, &TUMBLER, &SWIPE]) {
        1
    } else if is(&[&ABSTRACT, &SLIDER, &RANGE]) {
        // Only the keyboard gives buttons and sliders the focus on macOS.
        if cfg!(target_os = "macos") { 1 } else { 11 }
    } else if is(&[&MENU_BAR]) {
        2
    } else {
        0
    }
}

/// The handles of a range slider and the buttons of a spin box tell for themselves.
fn hover_parts(o: &Obj, e: &Pointer, inside: bool) {
    let (parts, item, hovered) = if o.is_class(&RANGE) {
        ([range::FIRST, range::SECOND], ranges::node::HANDLE, ranges::node::HOVERED)
    } else if ranges::is_spin(o) {
        ([spin::UP, spin::DOWN], ranges::indicator::INDICATOR, ranges::indicator::HOVERED)
    } else {
        return;
    };
    for part in parts.into_iter().filter_map(|p| o.group(p)) {
        let over = inside && part.obj(item).is_some_and(|i| item::contains(&i, e.at(&i)));
        part.set(hovered, over);
    }
}

struct ControlInput;
impl scene::Input for ControlInput {
    /// A control takes every press it's offered, also where it does nothing with it.
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        // What a popup shows doesn't let presses through to what is behind it.
        if popup::is_popup(o) {
            return true;
        }
        // Only a handler inside brings another button here. It goes on to what is behind unless it gives the focus.
        if o.is_class(&ABSTRACT) && e.button != Button::LEFT.0 {
            buttons::begin_silently(o);
            return o.num(i::FOCUS_POLICY) as u32 & focus::BY_CLICK != 0;
        }
        pointer(o, e.id, e.at(o), TouchPhase::Begin);
        !o.is_class(&CONTAINER)
    }
    fn double_press(&self, o: &Obj, e: &Pointer) -> bool {
        o.is_class(&ABSTRACT) && buttons::double_press(o, e.is_touch())
    }
    fn moved(&self, o: &Obj, e: &Pointer) {
        if !e.is_touch() {
            let inside = item::contains(o, e.at(o));
            if o.flag(c::HOVER_ENABLED) {
                o.set(c::HOVERED, inside)
            }
            hover_parts(o, e, inside);
        }
        pointer(o, e.id, e.at(o), TouchPhase::Update);
    }
    fn released(&self, o: &Obj, e: &Pointer) {
        pointer(o, e.id, e.at(o), TouchPhase::End);
        if o.is_class(&ABSTRACT) && e.buttons != 0 {
            buttons::begin_silently(o)
        }
    }
    fn canceled(&self, o: &Obj) {
        pointer(o, 0, Point::default(), TouchPhase::Cancel);
    }
    /// Each finger has a handle of its own.
    fn touch(&self, o: &Obj, e: &Pointer) -> bool {
        let phase = match e.phase {
            Phase::Press => TouchPhase::Begin,
            Phase::Move => TouchPhase::Update,
            Phase::Release => TouchPhase::End,
        };
        pointer(o, e.id, e.at(o), phase);
        true
    }
    /// Fingers drag what a scroll view shows, also from its bars.
    fn filter(&self, o: &Obj, _: &Obj, e: &Pointer) -> bool {
        if o.is_class(&scroll::VIEW) && e.phase == Phase::Press {
            scroll::set_bars_interactive(o, !e.is_touch())
        }
        false
    }
    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        let inside = how != Hover::Leave;
        o.set(c::HOVERED, inside);
        hover_parts(o, e, inside);
    }
    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        key(o, e)
    }
    fn wheel(&self, o: &Obj, e: &Wheel) -> bool {
        let turned = if e.angle.y != 0. { e.angle.y } else { e.angle.x };
        let by = if o.is_class(&COMBO) {
            if e.angle.y > 0. { 1. } else { -1. }
        } else if sliding::slides(o) || ranges::is_spin(o) {
            turned / NOTCH
        } else {
            turned.signum()
        };
        // Nothing behind a popup scrolls with the wheel over it.
        popup::is_popup(o) || o.flag(c::WHEEL) && (o.is_class(&scroll::VIEW) || adjust(o, by))
    }
    fn editable(&self, o: &Obj) -> bool {
        o.is_class(&COMBO) && o.flag(cb::EDITABLE)
    }
    fn focus_reason(&self, o: &Obj, reason: u32) {
        let old = o.num(c::FOCUS_REASON) as u32;
        if old == reason || hands_on(o) {
            return;
        }
        o.set_quiet(c::FOCUS_REASON, reason);
        item::update(o);
        o.announce(c::FOCUS_REASON);
        if focus::is_seen(old) != focus::is_seen(reason) {
            o.announce(c::VISUAL_FOCUS)
        }
    }
    fn focusing(&self, o: &Obj, on: bool, _: u32) {
        if !on && o.is_class(&ABSTRACT) {
            buttons::lose(o)
        }
        if !on && o.is_class(&COMBO) {
            combo::lose(o)
        }
    }
    fn focused(&self, o: &Obj, on: bool, reason: u32) {
        if on {
            editing::focused(o, reason)
        }
        if focus::is_seen(o.num(c::FOCUS_REASON) as u32) {
            o.announce(c::VISUAL_FOCUS)
        }
    }
}

/// A stack hands the focus on to its page.
fn hands_on(o: &Obj) -> bool {
    o.is_class(&STACK) && focus::scoped_item(o).is_some()
}

pub(crate) fn has_visual_focus(o: &Obj) -> bool {
    o.flag(i::ACTIVE_FOCUS) && !hands_on(o) && focus::is_seen(o.num(c::FOCUS_REASON) as u32)
}
