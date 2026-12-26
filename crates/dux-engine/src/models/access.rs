//! `delegateModelAccess`: whether what delegates write reaches the model, and how a view shares it with its
//! `DelegateModel`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::models::delegate_model::delegate_model;
use crate::models::delegates::Delegates;
use crate::object::{Obj, WeakObj};
use crate::types::{SigId, Slot};
use crate::value::Value;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Access {
    /// Names reach the model, required properties don't, and writing one ends its following.
    #[default]
    Qt5ReadWrite,
    ReadOnly,
    ReadWrite,
}

impl Access {
    pub fn of(v: &Value) -> Self {
        match v.number() {
            1.0 => Self::ReadOnly,
            2.0 => Self::ReadWrite,
            _ => Self::Qt5ReadWrite,
        }
    }
}

/// The property as a view has it: its own, or that of the `DelegateModel` it shows.
pub struct Shared {
    slot: Slot,
    /// What the view itself was given.
    wanted: Rc<Cell<Option<f64>>>,
    link: RefCell<Option<(WeakObj, u64)>>,
}

fn shared_model(v: &Value) -> Option<Obj> {
    v.as_object().filter(|m| m.is_class(&crate::models::delegate_model::DELEGATE_MODEL))
}

impl Shared {
    pub fn new(slot: Slot) -> Self {
        Self { slot, wanted: Rc::default(), link: RefCell::default() }
    }

    /// For the view's `filter`. `true` when the view has to make its items again.
    pub fn write(&self, o: &Obj, model: &Value, value: &Value) -> bool {
        if let Some(m) = shared_model(model) {
            self.wanted.set(Some(value.number()));
            if self.link.borrow().is_some() {
                m.set(delegate_model::ACCESS, value.clone());
            } else {
                o.set_quiet(self.slot, value.clone());
            }
            return false;
        }
        if model.as_object().is_some_and(|m| m.as_instances().is_some()) {
            o.warn("Cannot set a delegateModelAccess on an explicitly provided non-DelegateModel");
            return false;
        }
        self.wanted.set(Some(value.number()));
        if o.num(self.slot) == value.number() {
            return false;
        }
        o.set_quiet(self.slot, value.clone());
        o.announce(self.slot);
        true
    }

    /// The view shows another model.
    pub fn follow(&self, o: &Obj, model: &Value, own: &Delegates) {
        let old = self.link.take();
        let had = old.is_some();
        if let Some((m, id)) = old {
            m.disconnect(id);
        }
        if let Some(m) = shared_model(model) {
            let (view, slot, wanted) = (o.downgrade(), self.slot, self.wanted.clone());
            if let Some(w) = wanted.get() {
                m.set(delegate_model::ACCESS, w);
            }
            Self::take(o, slot, m.num(delegate_model::ACCESS));
            let id = m.on(SigId::changed(delegate_model::ACCESS), move |m, _| {
                let Some(o) = view.upgrade() else { return };
                let now = m.num(delegate_model::ACCESS);
                if wanted.get().is_some_and(|w| w != now) {
                    wanted.set(None);
                    o.warn("Explicitly set delegateModelAccess is externally overridden");
                }
                Self::take(&o, slot, now);
            });
            *self.link.borrow_mut() = Some((m.downgrade(), id));
        } else if had {
            self.wanted.set(None);
            o.set_quiet(self.slot, 0.0);
        }
        own.set_access(Access::of(&o.get(self.slot)));
    }

    fn take(o: &Obj, slot: Slot, n: f64) {
        if o.num(slot) != n {
            o.set_quiet(slot, n);
            o.announce(slot);
        }
    }
}
