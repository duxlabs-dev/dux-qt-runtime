//! `Binding`: a value for a property of another object, for as long as it is wanted.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::atom::Atom;
use crate::binding::Binding;
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::create::CustomValue;
use crate::object::{Obj, WeakObj};
use crate::types::{Interceptor, Native, Slot, flag};
use crate::value::Value;

class! {
    pub BINDING "Binding": QT_OBJECT, mod binding {
        state: |_| Rc::new(State::default());
        custom: true;
        props {
            TARGET "target": Ty::Object("");
            PROPERTY "property": Ty::String;
            VALUE "value": Ty::Var, flag::ALWAYS;
            WHEN "when": Ty::Bool;
            DELAYED "delayed": Ty::Bool;
            RESTORE "restoreMode": Ty::Enum("RestorationMode") => Def::Num(3.0);
        }
        notify {
            "objectChanged" => "target";
        }
        enums {
            "RestorationMode" { RestoreNone = 0, RestoreBinding = 1, RestoreValue = 2, RestoreBindingOrValue = 3 }
        }
    }
}

const RESTORE_BINDING: u32 = 1;
const RESTORE_VALUE: u32 = 2;

#[derive(Default)]
struct State {
    /// What `target`, `property` and `value` say.
    own: Entry,
    /// Those written as `item.width: 5`.
    named: RefCell<Vec<Rc<Named>>>,
    /// The property of `Binding on x`.
    on: RefCell<Option<Place>>,
    /// `when` was given: without it the values always count.
    conditional: Cell<bool>,
    /// A delayed value waits for the next turn of the loop.
    waiting: Cell<bool>,
    /// Keeps the values of `named` current.
    running: RefCell<Vec<Rc<Binding>>>,
}

struct Named {
    path: Rc<str>,
    given: CustomValue,
    value: RefCell<Value>,
    entry: Entry,
}

#[derive(Default)]
struct Entry(RefCell<Option<Held>>);

#[derive(Clone)]
struct Place {
    target: WeakObj,
    slot: Slot,
    field: Option<Atom>,
}

/// A property that has our value now, and what it had before.
struct Held {
    place: Place,
    written: Value,
    binding: Option<Rc<Binding>>,
    before: Value,
}

impl Place {
    fn same(&self, o: &Self) -> bool {
        self.target.same(&o.target) && self.slot == o.slot && self.field == o.field
    }

    /// `width`, `font.bold` or `anchors.leftMargin` of an object. The error is what is wrong with the name.
    fn find(target: &Obj, path: &str) -> Result<Self, &'static str> {
        const MISSING: &str = "Property '{path}' does not exist on {}.";
        let (head, rest) = path.split_once('.').map_or((path, None), |(h, r)| (h, Some(r)));
        let slot = target.ty().slot(Atom::new(head)).ok_or(MISSING)?;
        let Some(rest) = rest else {
            let fixed = target.ty().brief(slot).has(flag::READONLY);
            return if fixed {
                Err("Property '{path}' on {} is read-only.")
            } else {
                Ok(Self { target: target.downgrade(), slot, field: None })
            };
        };
        match target.get(slot) {
            Value::Object(o) => Self::find(&o, rest),
            v => {
                let field = Atom::new(rest);
                crate::valuetype::get(&v, field).ok_or(MISSING)?;
                Ok(Self { target: target.downgrade(), slot, field: Some(field) })
            }
        }
    }

    fn get(&self, o: &Obj) -> Value {
        let v = o.get(self.slot);
        match self.field {
            Some(f) => crate::valuetype::get(&v, f).unwrap_or_default(),
            None => v,
        }
    }
}

impl Held {
    /// Gives the property back, unless someone else wrote to it since.
    fn end(self, mode: u32) {
        let Some(o) = self.place.target.upgrade().filter(|o| !o.is_ending()) else { return };
        // Nor when it is a JS object, which Qt never finds equal.
        if matches!(self.written, Value::Js(_)) || !self.place.get(&o).same(&self.written) {
            return;
        }
        match self.binding {
            Some(b) if mode & RESTORE_BINDING != 0 => b.restore(),
            None if mode & RESTORE_VALUE != 0 => {
                let _ = match self.place.field {
                    Some(f) => o.write_field(self.place.slot, f, self.before),
                    None => o.write(self.place.slot, self.before),
                };
            }
            _ => {}
        }
    }
}

impl Entry {
    fn end(&self, mode: u32) {
        let held = self.0.take();
        if let Some(h) = held {
            h.end(mode);
        }
    }

    /// Makes the property hold `value`. Without a place or a value, what was held before ends.
    fn update(&self, mode: u32, place: Option<Place>, value: &Value) {
        let moved = match (&*self.0.borrow(), &place) {
            (Some(h), Some(p)) => !h.place.same(p),
            (Some(_), None) => true,
            (None, _) => false,
        };
        if moved {
            self.end(mode);
        }
        let Some(p) = place else { return };
        let Some(o) = p.target.upgrade() else { return };
        if matches!(value, Value::Undefined) {
            return;
        }
        if self.0.borrow().is_none() {
            let held = Held {
                binding: o.binding_at(p.slot, p.field),
                before: p.get(&o),
                written: Value::Undefined,
                place: p.clone(),
            };
            o.unbind(p.slot, p.field);
            *self.0.borrow_mut() = Some(held);
        }
        let info = &o.ty().props[p.slot];
        let written = match p.field {
            Some(f) => {
                let whole = crate::valuetype::set(&o.get(p.slot), f, value);
                whole.and_then(|v| crate::valuetype::get(&v, f))
            }
            None => crate::coerce::to(o.engine(), &info.ty, value.clone()).ok(),
        };
        // Told first: a handler of the write may end this one.
        if let (Some(h), Some(v)) = (&mut *self.0.borrow_mut(), written) {
            h.written = v;
        }
        // Like Qt, which says nothing of a value that doesn't fit.
        let _ = match p.field {
            Some(f) => {
                o.unbind(p.slot, p.field);
                o.write_field(p.slot, f, value.clone())
            }
            None => {
                o.unbind(p.slot, None);
                o.write(p.slot, value.clone())
            }
        };
    }
}

impl State {
    fn wanted(&self, o: &Obj) -> bool {
        !self.conditional.get() || o.flag(binding::WHEN)
    }

    fn place(&self, o: &Obj) -> Option<Place> {
        if let Some(p) = &*self.on.borrow() {
            return Some(p.clone());
        }
        let target = o.obj(binding::TARGET)?;
        let path = o.string(binding::PROPERTY);
        self.look(o, &target, &path)
    }

    fn look(&self, o: &Obj, target: &Obj, path: &str) -> Option<Place> {
        // The attached type belongs to the binding's imports, even if its target
        // is a native item such as a window's contentItem.
        let place = if let Some((name, rest)) = path.split_once('.')
            && name.starts_with(char::is_uppercase)
            && let Some(class) = o.ctx().and_then(|c| c.doc().attached(None, Atom::new(name)))
        {
            Place::find(&target.attached(class), rest)
        } else {
            Place::find(target, path)
        };
        match place {
            Ok(p) => Some(p),
            Err(why) => {
                o.warn(&why.replace("{}", &target.type_name()).replace("{path}", path));
                None
            }
        }
    }

    fn named_place(&self, o: &Obj, path: &str) -> Option<Place> {
        let (id, rest) = path.split_once('.')?;
        let (id, ctx) = (Atom::new(id), o.ctx()?);
        let found = ctx.chain().find_map(|c| c.id_named(id)).flatten();
        let Some(target) = found else {
            o.warn(&format!("Unknown name \"{path}\". The binding is ignored."));
            return None;
        };
        self.look(o, &target, rest)
    }

    fn update(&self, o: &Obj) {
        if !o.is_complete() {
            return;
        }
        let (on, mode) = (self.wanted(o), o.num(binding::RESTORE) as u32);
        o.engine().untracked(|| {
            let place = if on { self.place(o) } else { None };
            self.own.update(mode, place, &o.get(binding::VALUE));
            let named = self.named.borrow().clone();
            named.iter().for_each(|n| self.update_named(o, n));
        });
    }

    fn update_named(&self, o: &Obj, n: &Named) {
        if !o.is_complete() {
            return;
        }
        let place = if self.wanted(o) { self.named_place(o, &n.path) } else { None };
        let v = n.value.borrow().clone();
        n.entry.update(o.num(binding::RESTORE) as u32, place, &v);
    }

    /// A value changed. A delayed one is written once, however often it changes until then.
    fn value_changed(&self, o: &Obj) {
        if !o.is_complete() {
            return;
        }
        if !o.flag(binding::DELAYED) {
            return self.update(o);
        }
        if !self.waiting.replace(true) {
            let me = o.downgrade();
            o.engine().later(move || {
                let Some(o) = me.upgrade() else { return };
                if let Some(s) = o.state::<Self>() {
                    s.waiting.set(false);
                    s.update(&o);
                }
            });
        }
    }

    /// Runs the code of `item.width: ...` now, and again when what it read changes.
    fn follow(&self, o: &Obj, n: &Rc<Named>) {
        let CustomValue::Script { scope, func } = &n.given else { return };
        let (scope, func, n, me) = (scope.clone(), *func, Rc::downgrade(n), o.downgrade());
        let b = Binding::effect(o, move || {
            let (Some(o), Some(n)) = (me.upgrade(), n.upgrade()) else { return };
            match scope.eval(func) {
                Ok(v) => {
                    *n.value.borrow_mut() = v;
                    if let Some(s) = o.state::<Self>() {
                        o.engine().untracked(|| {
                            if o.flag(binding::DELAYED) { s.value_changed(&o) } else { s.update_named(&o, &n) }
                        });
                    }
                }
                Err(e) => o.engine().warn(&scope.place(e, func)),
            }
        });
        self.running.borrow_mut().push(b);
    }
}

impl Native for State {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            binding::VALUE => self.value_changed(o),
            binding::TARGET | binding::PROPERTY | binding::WHEN => self.update(o),
            _ => {}
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == binding::WHEN && !self.conditional.replace(true) && !value.truthy() {
            // No change of the property, but one in what it means.
            self.update(o);
        }
        Some(value)
    }

    fn complete(&self, o: &Obj) {
        let named = self.named.borrow().clone();
        named.iter().for_each(|n| self.follow(o, n));
        self.update(o);
    }

    fn leaving(&self, o: &Obj) {
        let mode = o.num(binding::RESTORE) as u32;
        self.running.take().iter().for_each(|b| b.stop());
        let (own, named) = (self.own.0.take(), self.named.take());
        // One that goes with the instance it is a part of leaves its values where they are.
        if o.ctx().is_some_and(|c| c.root().is_none_or(|root| root != *o && root.is_ending())) {
            return;
        }
        own.into_iter().for_each(|h| h.end(mode));
        named.iter().for_each(|n| n.entry.end(mode));
    }

    fn custom(&self, _: &Obj, name: Atom, value: CustomValue) {
        let now = match &value {
            CustomValue::Value(v) => v.clone(),
            CustomValue::Object(v) => Value::Object(v.clone()),
            CustomValue::Script { .. } => Value::Undefined,
        };
        let n = Named { path: name.str().into(), given: value, value: RefCell::new(now), entry: Entry::default() };
        self.named.borrow_mut().push(Rc::new(n));
    }

    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        Some(self)
    }
}

impl Interceptor for State {
    fn attach(&self, _: &Obj, target: &Obj, slot: Slot) {
        *self.on.borrow_mut() = Some(Place { target: target.downgrade(), slot, field: None });
    }

    fn intercept(&self, _: &Obj, _: &Obj, _: Slot, _: &Value) -> bool {
        false
    }
}
