//! What a TextField and a TextArea add to the presses of a TextInput and a TextEdit: they tell of each and may refuse
//! it, and the field itself gets a press only when it's known not to be a long one.
use crate::fields::{self, AREA};
use dux_engine::{Obj, SigId, Value, qt_api};
use dux_quick::{
    events::{self, mouse},
    field::field as f,
    focus,
    item::item as i,
    pointer::{Hover, Pointer},
    scene::{self, Input},
};
use dux_scene::{Button, ImeEvent, ImeState, KeyEvent};
use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

#[derive(Default)]
pub(crate) struct Presses {
    last: RefCell<Option<Pointer>>,
    /// The field below doesn't know of it yet.
    waiting: Cell<bool>,
    timer: Cell<Option<u64>>,
    /// The field below has the press.
    passed_on: Cell<bool>,
}

pub(crate) fn begin(o: &Obj) {
    scene::set_input(o, &Pressable);
    scene::set_buttons(o, Button::ALL.0);
}

fn below() -> &'static dyn Input {
    dux_quick::field::INPUT
}

fn presses(o: &Obj) -> &Presses {
    fields::presses(o).expect("only fields tell of presses")
}

/// Whether it was accepted.
fn tell(o: &Obj, signal: SigId, e: &Pointer, held: bool) -> bool {
    let ev = events::of_mouse(o, e);
    ev.set_quiet(mouse::WAS_HELD, held);
    o.emit(signal, &[Value::Object(ev.clone())]);
    ev.flag(mouse::ACCEPTED) && !o.is_destroyed()
}

fn wait(o: &Obj, e: &Pointer) {
    let p = presses(o);
    p.waiting.set(true);
    // The document keeps it from the views around, as when it selects.
    scene::set_keeps_grab(o, o.is_class(&AREA));
    let (me, e) = (o.downgrade(), e.clone());
    let ms = qt_api::style_hints(o.engine()).num(qt_api::hints::PRESS_AND_HOLD);
    p.timer.set(Some(o.engine().after(Duration::from_millis(ms as u64), move || {
        let Some(o) = me.upgrade() else { return };
        let p = presses(&o);
        p.timer.set(None);
        p.waiting.set(false);
        tell(&o, fields::signals(&o).held, &e, true);
    })));
}

fn stop_waiting(o: &Obj) -> Option<Pointer> {
    let p = presses(o);
    if let Some(id) = p.timer.take() {
        o.engine().cancel(id);
    }
    p.last.borrow().clone().filter(|_| p.waiting.take())
}

fn pass_on(o: &Obj, e: &Pointer) {
    presses(o).passed_on.set(true);
    below().press(o, e);
}

struct Pressable;

impl Input for Pressable {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        stop_waiting(o);
        presses(o).passed_on.set(false);
        presses(o).last.replace(Some(e.clone()));
        if !tell(o, fields::signals(o).pressed, e, false) {
            return false;
        }
        match Button(e.button) {
            Button::LEFT => wait(o, e),
            Button::MIDDLE => pass_on(o, e),
            _ if o.is_class(&AREA) && o.flag(f::FOCUS_ON_PRESS) && !o.flag(i::ACTIVE_FOCUS) => {
                focus::force(o, focus::BY_MOUSE)
            }
            _ => {}
        }
        true
    }

    fn double_press(&self, o: &Obj, e: &Pointer) -> bool {
        if e.button == Button::RIGHT.0 {
            return true;
        }
        if let Some(first) = stop_waiting(o) {
            pass_on(o, &first);
        }
        below().double_press(o, e)
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        if presses(o).waiting.get() {
            if !is_drag(o, e) {
                return;
            }
            if let Some(from) = stop_waiting(o) {
                pass_on(o, &from);
            }
        }
        if presses(o).passed_on.get() {
            below().moved(o, e);
        }
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        // The event is where the press was, in Qt as well.
        let at = presses(o).last.borrow().as_ref().map_or(e.scene, |p| p.scene);
        tell(o, fields::signals(o).released, &Pointer { scene: at, ..e.clone() }, false);
        if o.is_destroyed() {
            return;
        }
        if let Some(from) = stop_waiting(o) {
            pass_on(o, &from);
        }
        if presses(o).passed_on.take() {
            below().released(o, e);
        }
    }

    fn canceled(&self, o: &Obj) {
        stop_waiting(o);
        if presses(o).passed_on.take() {
            below().canceled(o);
        }
        scene::set_keeps_grab(o, false);
    }

    fn hover(&self, o: &Obj, _: &Pointer, how: Hover) {
        o.set(fields::signals(o).hovered, how != Hover::Leave);
    }

    fn focus_reason(&self, o: &Obj, reason: u32) {
        o.set(fields::signals(o).focus_reason, f64::from(reason));
    }

    fn focusing(&self, o: &Obj, on: bool, reason: u32) {
        below().focusing(o, on, reason);
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        below().key(o, e)
    }

    fn overrides_shortcut(&self, o: &Obj, e: &KeyEvent) -> bool {
        below().overrides_shortcut(o, e)
    }

    fn editable(&self, o: &Obj) -> bool {
        below().editable(o)
    }

    fn ime_state(&self, o: &Obj) -> Option<ImeState> {
        below().ime_state(o)
    }

    fn ime(&self, o: &Obj, e: &ImeEvent) -> bool {
        below().ime(o, e)
    }

    fn ime_end(&self, o: &Obj, commit: bool) {
        below().ime_end(o, commit);
    }
}

/// Sideways only: up and down may be for the view around it.
fn is_drag(o: &Obj, e: &Pointer) -> bool {
    (e.scene.x - e.press.x).abs() > qt_api::drag_distance(o.engine())
}
