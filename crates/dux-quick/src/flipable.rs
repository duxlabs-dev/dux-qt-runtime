//! `Flipable`: two items back to back, of which one shows.

use std::cell::Cell;
use std::rc::Rc;

use dux_engine::{Native, Obj, Slot, Value, class};

use crate::item::{self, ITEM, item as i, set_parent_item};

/// A side seen from its edge is still the front.
const EDGE: f64 = 1e-9;

class! {
    pub FLIPABLE "Flipable": ITEM, mod flipable {
        state: |_| Rc::new(Sides::default());
        props {
            FRONT "front": Ty::Object("Item");
            BACK "back": Ty::Object("Item");
            SIDE "side": Ty::Enum("Side"), flag::READONLY;
        }
        enums { "Side" { Front = 0, Back = 1 } }
    }
}

#[derive(Default)]
struct Sides {
    back: Cell<bool>,
}

impl Native for Sides {
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let name = match slot {
            flipable::FRONT => "front",
            flipable::BACK => "back",
            _ => return Some(value),
        };
        if o.obj(slot).is_none() {
            return Some(value);
        }
        o.warn(&format!("{name} is a write-once property"));
        None
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if !matches!(slot, flipable::FRONT | flipable::BACK) {
            return;
        }
        let Some(side) = o.obj(slot) else { return };
        set_parent_item(&side, Some(o));
        show(&side, self.back.get() == (slot == flipable::BACK));
    }
}

fn show(side: &Obj, on: bool) {
    side.set(i::OPACITY, if on { 1.0 } else { 0.0 });
    side.set(i::ENABLED, on);
}

/// An item was turned or scaled. Only its own transform counts.
pub(crate) fn turned(o: &Obj) {
    if !o.is_class(&FLIPABLE) {
        return;
    }
    let sides = o.state::<Sides>().expect("a flipable has sides");
    let [a, b, c, d, ..] = item::to_parent(o).0;
    let back = a * d - b * c < -EDGE;
    if sides.back.replace(back) == back {
        return;
    }
    for (slot, on) in [(flipable::FRONT, !back), (flipable::BACK, back)] {
        if let Some(side) = o.obj(slot) {
            show(&side, on);
        }
    }
    o.set(flipable::SIDE, f64::from(u8::from(back)));
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register("QtQuick", &[], &[("Flipable", &FLIPABLE)]);
}
