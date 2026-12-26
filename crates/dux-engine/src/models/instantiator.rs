//! `Instantiator`: objects of any type for the rows of a model.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::builtin::QT_OBJECT;
use crate::class;
use crate::incubate::Mode;
use crate::model::Change;
use crate::models::access::{Access, Shared};
use crate::models::delegates::{self, Event, Instances};
use crate::object::Obj;
use crate::types::{Native, Slot};
use crate::value::Value;

class! {
    pub INSTANTIATOR "Instantiator": QT_OBJECT, mod instantiator {
        state: |o| Rc::new(State::new(o));
        default: "delegate";
        props {
            ACTIVE "active": Ty::Bool => Def::Bool(true);
            ASYNC "asynchronous": Ty::Bool;
            MODEL "model": Ty::Var => Def::Num(1.0);
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            DELEGATE "delegate": Ty::Component;
            OBJECT "object": Ty::Object(""), flag::READONLY | flag::COMPUTED;
            ACCESS "delegateModelAccess": Ty::Enum("DelegateModelAccess"), flag::FINAL;
        }
        signals { ADDED "objectAdded"("index", "object"); REMOVED "objectRemoved"("index", "object"); }
        methods {
            "objectAt(int)" => |o, a| {
                let i = a.first().map_or(f64::NAN, Value::number);
                let all = o.state::<State>().map(|s| s.objects.borrow().clone()).unwrap_or_default();
                Ok(Value::object(if i >= 0.0 { all.get(i as usize).cloned().flatten() } else { None }))
            };
        }
    }
}

struct State {
    source: RefCell<Rc<dyn Instances>>,
    own: delegates::Delegates,
    access: Shared,
    listener: delegates::Listener,
    /// By row. Empty where one is still being made.
    objects: RefCell<Vec<Option<Obj>>>,
    /// Being filled: `count` is told once, at the end.
    filling: Cell<bool>,
}

impl State {
    fn new(o: &Obj) -> Self {
        let me = o.downgrade();
        let listener: delegates::Listener = Rc::new(move |e| {
            if let Some(o) = me.upgrade()
                && let Some(s) = o.state::<Self>()
            {
                s.heard(&o, e);
            }
        });
        let own = delegates::Delegates::new(o);
        own.watch(&listener);
        Self {
            source: RefCell::new(Rc::new(own.clone())),
            own,
            access: Shared::new(instantiator::ACCESS),
            listener,
            objects: RefCell::default(),
            filling: Cell::new(false),
        }
    }

    fn source(&self) -> Rc<dyn Instances> {
        self.source.borrow().clone()
    }

    fn heard(&self, o: &Obj, e: &Event<'_>) {
        match e {
            Event::Init(_, object) => object.set_parent(Some(o)),
            Event::Made(at, _) => self.made(o, *at),
            Event::Rows(all) => all.iter().for_each(|c| self.rows_changed(o, c)),
            Event::Leaving(_) | Event::Pooled(_) | Event::Reused(..) => {}
        }
    }

    fn made(&self, o: &Obj, at: usize) {
        let Some(object) = self.source().object(at, Mode::Now) else { return };
        let grew = {
            let mut all = self.objects.borrow_mut();
            let grew = all.len() <= at;
            if grew {
                all.resize(at + 1, None);
            }
            if all[at].is_some() {
                drop(all);
                self.source().release(&object, false);
                return;
            }
            all[at] = Some(object.clone());
            grew
        };
        if at == 0 {
            o.announce(instantiator::OBJECT);
        }
        o.emit(instantiator::ADDED, &[Value::from(at), Value::Object(object)]);
        if grew && !self.filling.get() {
            o.announce(instantiator::COUNT);
        }
    }

    fn fill(&self, o: &Obj, from: usize, count: usize) {
        let mode = if o.flag(instantiator::ASYNC) { Mode::Later } else { Mode::Now };
        self.filling.set(true);
        for i in from..from + count {
            if let Some(object) = self.source().object(i, mode) {
                // One that existed before isn't told of again.
                self.made(o, i);
                self.source().release(&object, false);
            }
        }
        self.filling.set(false);
    }

    fn regenerate(&self, o: &Obj) {
        if !o.is_complete() {
            return;
        }
        let before = self.objects.borrow().len();
        self.clear(o);
        if o.flag(instantiator::ACTIVE) {
            let count = self.source().count();
            // Pending delegates already count, even though objectAt still returns null.
            if o.flag(instantiator::ASYNC) {
                self.objects.borrow_mut().resize(count, None);
            }
            self.fill(o, 0, count);
        }
        if before > 0 || !self.objects.borrow().is_empty() {
            o.announce(instantiator::COUNT);
        }
    }

    fn clear(&self, o: &Obj) {
        if self.objects.borrow().is_empty() {
            return;
        }
        let all = self.objects.borrow().clone();
        for (i, object) in all.iter().enumerate() {
            if let Some(object) = object {
                o.emit(instantiator::REMOVED, &[Value::from(i), Value::Object(object.clone())]);
                self.source().release(object, false);
            }
        }
        self.objects.borrow_mut().clear();
        o.announce(instantiator::OBJECT);
    }

    fn rows_changed(&self, o: &Obj, c: &Change) {
        if !o.is_complete() || !o.flag(instantiator::ACTIVE) {
            return;
        }
        match *c {
            Change::Reset => {
                self.regenerate(o);
            }
            Change::Data { .. } => {}
            Change::Move { from, to, count } => {
                let mut all = self.objects.borrow_mut();
                if from + count <= all.len() {
                    let taken: Vec<_> = all.drain(from..from + count).collect();
                    all.splice(to..to, taken);
                }
            }
            Change::Remove { at, count } => {
                for _ in 0..count {
                    let gone = {
                        let mut all = self.objects.borrow_mut();
                        if at < all.len() { all.remove(at) } else { None }
                    };
                    let Some(object) = gone else { continue };
                    o.emit(instantiator::REMOVED, &[Value::from(at), Value::Object(object.clone())]);
                    self.source().release(&object, false);
                    if at == 0 {
                        o.announce(instantiator::OBJECT);
                    }
                }
                o.announce(instantiator::COUNT);
            }
            Change::Insert { at, count } => {
                {
                    let mut all = self.objects.borrow_mut();
                    let at = at.min(all.len());
                    all.splice(at..at, std::iter::repeat_n(None, count));
                }
                self.fill(o, at, count);
                o.announce(instantiator::COUNT);
            }
        }
    }

    fn take_model(&self, o: &Obj) {
        let v = o.get(instantiator::MODEL);
        self.own.set_model(&v);
        self.access.follow(o, &v, &self.own);
        *self.source.borrow_mut() = match v.as_object().and_then(|m| m.as_instances()) {
            Some(s) => {
                s.watch(&self.listener);
                s
            }
            None => Rc::new(self.own.clone()),
        };
    }
}

impl Native for State {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == instantiator::MODEL {
            self.clear(o);
            self.take_model(o);
            self.regenerate(o);
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == instantiator::ACCESS {
            if self.access.write(o, &o.get(instantiator::MODEL), &value) && o.is_complete() {
                self.own.set_access(Access::of(&value));
                self.regenerate(o);
            }
            return None;
        }
        if slot == instantiator::MODEL && o.is_complete() {
            if !self.own.has_equal(&o.get(slot), &value) {
                o.set_quiet(slot, value);
                self.changed(o, slot, &Value::Undefined);
                o.announce(slot);
            }
            return None;
        }
        if !o.is_complete()
            || !matches!(slot, instantiator::ACTIVE | instantiator::DELEGATE)
            || o.get(slot).same(&value)
        {
            return Some(value);
        }
        // These two are announced before anything is made for them.
        o.set_quiet(slot, value);
        o.announce(slot);
        if slot == instantiator::DELEGATE {
            self.own.set_delegate(o.obj(slot));
        }
        self.regenerate(o);
        None
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        match slot {
            instantiator::COUNT => Value::from(self.objects.borrow().len()),
            instantiator::OBJECT => Value::object(self.objects.borrow().first().cloned().flatten()),
            _ => Value::Undefined,
        }
    }

    fn complete(&self, o: &Obj) {
        self.own.set_delegate(o.obj(instantiator::DELEGATE));
        self.take_model(o);
        self.regenerate(o);
    }

    fn destroyed(&self, _: &Obj) {
        self.objects.take();
        self.own.clear();
    }
}
