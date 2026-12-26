//! `DelegateChooser` and `DelegateChoice`: another delegate for each kind of row.

use std::rc::Rc;

use crate::builtin::{COMPONENT, QT_OBJECT};
use crate::class;
use crate::object::Obj;
use crate::types::{Native, SigId, Slot};
use crate::value::Value;

class! {
    pub DELEGATE_CHOOSER "DelegateChooser": COMPONENT, mod chooser {
        state: |_| Rc::new(Chooser);
        default: "choices";
        props { ROLE "role": Ty::String; CHOICES "choices": Ty::List("DelegateChoice"); }
        signals { CHANGED "delegateChanged"; }
    }
}

class! {
    pub DELEGATE_CHOICE "DelegateChoice": QT_OBJECT, mod choice {
        state: |_| Rc::new(Choice);
        default: "delegate";
        tells: true;
        props {
            ROLE_VALUE "roleValue": Ty::Var, flag::FINAL;
            ROW "row": Ty::Int, flag::FINAL => Def::Num(-1.0);
            INDEX "index": Ty::Int, flag::FINAL => Def::Num(-1.0);
            COLUMN "column": Ty::Int, flag::FINAL => Def::Num(-1.0);
            DELEGATE "delegate": Ty::Component, flag::FINAL;
        }
        signals {
            CHOICE_CHANGED "changed";
        }
    }
}

struct Chooser;

impl Native for Chooser {
    fn list_changed(&self, o: &Obj, slot: Slot) {
        if slot == chooser::CHOICES
            && let Value::List(l) = o.get(slot)
        {
            l.to_vec().iter().for_each(|c| {
                if c.parent().is_none() {
                    c.set_parent(Some(o));
                }
            });
            if o.is_complete() {
                o.emit(chooser::CHANGED, &[]);
            }
        }
    }
}

struct Choice;

impl Native for Choice {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        // Two names for one number.
        match slot {
            choice::ROW => o.set(choice::INDEX, o.num(slot)),
            choice::INDEX => o.set(choice::ROW, o.num(slot)),
            _ => {}
        }
        let own = o.parent().filter(|p| o.is_complete() && p.is_class(&DELEGATE_CHOOSER));
        if let Some(c) = own
            && slot >= choice::ROLE_VALUE
            && slot != choice::INDEX
        {
            c.emit(chooser::CHANGED, &[]);
        }
    }

    fn announced(&self, o: &Obj, slot: Slot) {
        // `row` tells for both.
        if slot >= choice::ROLE_VALUE && slot != choice::INDEX {
            o.emit(choice::CHOICE_CHANGED, &[]);
        }
    }
}

/// The signal a chooser gives when rows may get another delegate.
pub const CHANGED: SigId = chooser::CHANGED;

pub fn is_chooser(delegate: &Obj) -> bool {
    delegate.is_class(&DELEGATE_CHOOSER)
}

/// The role that decides, of this chooser.
pub fn role(chooser: &Obj) -> Rc<str> {
    chooser.string(chooser::ROLE)
}

/// The component for a row. `value` reads one of its roles.
pub fn choose(delegate: &Obj, row: usize, value: &dyn Fn(&str) -> Value) -> Option<Obj> {
    if !is_chooser(delegate) {
        return Some(delegate.clone());
    }
    let role = role(delegate);
    let v = if role.is_empty() { Value::Undefined } else { value(&role) };
    let Value::List(all) = delegate.get(chooser::CHOICES) else { return None };
    let at = |c: &Obj, slot: Slot, n: f64| c.num(slot) < 0.0 || c.num(slot) == n;
    all.to_vec()
        .iter()
        .filter(|c| at(c, choice::ROW, row as f64) && at(c, choice::COLUMN, 0.0))
        .find(|c| match c.get(choice::ROLE_VALUE) {
            Value::Undefined => true,
            want => equal(&want, &v),
        })
        .and_then(|c| choose(&c.obj(choice::DELEGATE)?, row, value))
}

/// A number and its text are the same here.
fn equal(want: &Value, v: &Value) -> bool {
    let plain = |v: &Value| matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_));
    want.same(v) || (plain(want) && plain(v) && want.text() == v.text())
}
