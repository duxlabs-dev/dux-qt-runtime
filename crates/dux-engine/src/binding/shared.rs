//! One calculation per linked site and one subscription per singleton slot.
//! A destination still writes at its own place in the notification order.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use super::{Arithmetic, Binding, Code, Path, Scalar, Source};
use crate::context::{Found, Scope};
use crate::object::{Obj, WeakObj};
use crate::types::{Member, PropTy, Slot, Ty, flag};
use crate::value::Value;

pub(crate) struct Shared {
    source: WeakObj,
    input: Slot,
    scalar: Scalar,
    pub slot: Slot,
    readers: Rc<Readers>,
    cached: RefCell<Option<(u64, Value)>>,
    location: (Rc<str>, dux_qml::unit::Pos),
    #[cfg(feature = "profile-qml")]
    profile: (crate::link::Doc, u32),
}

#[derive(Default)]
pub(crate) struct Readers {
    version: Cell<u64>,
    list: RefCell<Rc<Vec<Destination>>>,
    writing: RefCell<Vec<u64>>,
}

#[derive(Clone)]
pub(crate) struct Destination {
    pub id: u64,
    target: WeakObj,
    node: Weak<Shared>,
}

impl Readers {
    pub fn snapshot(&self) -> Rc<Vec<Destination>> {
        self.list.borrow().clone()
    }

    pub fn is_empty(&self) -> bool {
        self.list.borrow().is_empty()
    }

    pub fn changed(&self) {
        self.version.set(self.version.get().wrapping_add(1));
    }

    fn add(&self, node: &Rc<Shared>, target: &Obj) -> u64 {
        let id = target.engine().next_id();
        Rc::make_mut(&mut self.list.borrow_mut()).push(Destination {
            id,
            target: target.downgrade(),
            node: Rc::downgrade(node),
        });
        id
    }

    fn remove(&self, id: u64) {
        let mut list = self.list.borrow_mut();
        let list = Rc::make_mut(&mut list);
        if let Ok(i) = list.binary_search_by_key(&id, |d| d.id) {
            list.remove(i);
        }
    }
}

impl Destination {
    pub fn notify(&self) {
        if let Some(o) = self.target.upgrade()
            && let Some(node) = self.node.upgrade()
            && o.has_shared(node.slot, self.id)
        {
            node.deliver(&o, self.id);
        }
    }
}

impl Shared {
    pub fn prepare(scope: &Rc<Scope>, code: &Code, target: &Obj) -> Option<Rc<Self>> {
        let scalar = code.scalar?;
        if !matches!(scalar.path, Path::Member) || code.field.is_some() {
            return None;
        }
        let doc = scope.ctx.doc();
        let Found::Constant(Value::Object(source)) = scope.find(scalar.input) else { return None };
        if !source.ty().singleton || !source.is_complete() || !source.ty().shadowed.is_empty() {
            return None;
        }
        let Member::Prop(input) = source.ty().member(scalar.member)? else { return None };
        let from = &source.ty().props[input];
        let to = &target.ty().props[code.slot];
        // Only stored primitives. A getter, alias, mutable JS object or
        // coercion can observe which instance asked or produce an exception.
        let number = |ty| matches!(ty, PropTy::Native(Ty::Int | Ty::Real));
        if from.has(flag::ALIAS | flag::COMPUTED)
            || from.has(flag::CONSTANT) && !source.ty().brief(input).declared()
            || to.has(flag::ALIAS)
            || !match scalar.op {
                Arithmetic::Not => matches!(from.ty, PropTy::Native(Ty::Bool)) && to.ty == from.ty,
                Arithmetic::Copy
                    if from.ty == to.ty && matches!(from.ty, PropTy::Native(Ty::String | Ty::Bool | Ty::Color)) =>
                {
                    true
                }
                _ => number(from.ty) && number(to.ty),
            }
        {
            return None;
        }
        source.ready_value(input)?;
        Some(Rc::new(Self {
            source: source.downgrade(),
            input,
            scalar,
            slot: code.slot,
            readers: source.shared_readers(input),
            cached: RefCell::default(),
            location: (doc.url().clone(), code.pos),
            #[cfg(feature = "profile-qml")]
            profile: (doc.clone(), code.func),
        }))
    }

    pub fn join(self: &Rc<Self>, target: &Obj) -> u64 {
        self.readers.add(self, target)
    }

    pub fn leave(&self, id: u64) {
        if id != 0 {
            self.readers.remove(id)
        }
    }

    pub fn deliver(&self, target: &Obj, id: u64) {
        if self.readers.writing.borrow().contains(&id) {
            target.warn(&format!(
                "Binding loop detected for property \"{}\":\n{}:{}:{}",
                target.ty().props[self.slot].name,
                self.location.0,
                self.location.1.line,
                self.location.1.column
            ));
            return;
        }
        let version = self.readers.version.get();
        let value = {
            let mut cached = self.cached.borrow_mut();
            if let Some((v, x)) = &*cached
                && *v == version
            {
                x.clone()
            } else {
                let Some(source) = self.source.upgrade() else { return };
                let Some(x) = source.ready_value(self.input) else { return };
                let x = self.scalar.project(x);
                *cached = Some((version, x.clone()));
                #[cfg(feature = "delegate-profile")]
                crate::delegate_profile::count(|c| {
                    c.evaluations += 1;
                    c.first += 1;
                });
                #[cfg(feature = "profile-qml")]
                {
                    let count = &self.profile.0.counts(self.profile.1).native;
                    count.set(count.get() + 1);
                }
                x
            }
        };
        self.readers.writing.borrow_mut().push(id);
        if let Err(e) = target.write_bound(self.slot, value) {
            target.engine().warn(&e.at(&self.location.0, self.location.1));
        }
        self.readers.writing.borrow_mut().pop();
    }

    /// State and Binding restoration explicitly request a standalone handle.
    pub fn saved(&self, target: &Obj) -> Rc<Binding> {
        let source = self.source.clone();
        let input = self.input;
        let scalar = self.scalar;
        Binding::new(
            target,
            self.slot,
            None,
            Source::Native(Box::new(move || {
                source.upgrade().map_or(Value::Undefined, |o| scalar.project(o.read(input)))
            })),
        )
    }
}
