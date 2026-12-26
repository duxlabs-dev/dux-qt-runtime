//! `Synchronizer`: keeps two or more properties at the same value.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::object::Alias;
use dux_engine::{Atom, Engine, Interceptor, Native, Obj, SigId, Slot, Value, WeakObj, class, coerce};

class! {
    pub SYNCHRONIZER "Synchronizer": dux_engine::builtin::QT_OBJECT, mod sync {
        state: |_| Rc::new(Sync::default());
        props {
            SOURCE_OBJECT "sourceObject": Ty::Object(""), flag::FINAL;
            SOURCE_PROPERTY "sourceProperty": Ty::String, flag::FINAL;
            TARGET_OBJECT "targetObject": Ty::Object(""), flag::FINAL;
            TARGET_PROPERTY "targetProperty": Ty::String, flag::FINAL;
        }
        signals { BOUNCED "valueBounced"("object", "property"); IGNORED "valueIgnored"("object", "property"); }
    }
}

const SOURCE: usize = 0;
const TARGET: usize = 1;
const ON: usize = 2;
/// The aliases follow, in the order of their declaration.
const ALIASES: usize = 3;

#[derive(Default)]
struct Sync {
    parts: RefCell<Vec<Option<Rc<Part>>>>,
    /// A synchronization runs.
    busy: Cell<bool>,
    /// The property it's on, until its handlers are connected, which come first.
    on: RefCell<Option<(WeakObj, Slot)>>,
}

/// One of the properties.
struct Part {
    obj: WeakObj,
    slot: Slot,
    listener: Cell<u64>,
    /// While it is being set: what it should come to. Taken once it did, or came to something else.
    wanted: RefCell<Option<Value>>,
}

impl Part {
    fn is(&self, o: &Obj, slot: Slot) -> bool {
        self.obj.is(o) && self.slot == slot
    }

    fn let_go(&self) {
        if let Some(o) = self.obj.upgrade() {
            o.disconnect(self.listener.get());
        }
    }
}

fn state(o: &Obj) -> &Sync {
    o.state().expect("a synchronizer")
}

impl Sync {
    fn put(&self, o: &Obj, at: usize, part: Option<(Obj, Slot)>) {
        let part = part.map(|(obj, slot)| {
            let me = o.downgrade();
            let part =
                Rc::new(Part { obj: obj.downgrade(), slot, listener: Cell::default(), wanted: RefCell::default() });
            let from = Rc::downgrade(&part);
            part.listener.set(obj.on(SigId::changed(slot), move |_, _| {
                if let (Some(o), Some(part)) = (me.upgrade(), from.upgrade()) {
                    state(&o).heard(&o, &part);
                }
            }));
            part
        });
        let old = {
            let mut parts = self.parts.borrow_mut();
            if parts.len() <= at {
                parts.resize(at + 1, None);
            }
            std::mem::replace(&mut parts[at], part)
        };
        if let Some(old) = old {
            old.let_go();
        }
    }

    /// Finds the property that a pair of properties of the synchronizer names.
    fn find(&self, o: &Obj, at: usize, object: Slot, name: Slot) {
        let found = o.obj(object).and_then(|target| {
            let name = o.string(name);
            if name.is_empty() {
                return None;
            }
            let slot = target.ty().slot(Atom::new(&name));
            if slot.is_none() {
                o.warn(&format!("Target object has no property called {name}"));
            }
            Some((target, slot?))
        });
        self.put(o, at, found);
    }

    fn heard(&self, o: &Obj, part: &Rc<Part>) {
        let Some(obj) = part.obj.upgrade() else { return };
        if !self.busy.get() {
            self.spread(o, part);
            return;
        }
        // Later changes of a part that has settled are those of its own handlers, and don't go round either.
        let Some(wanted) = part.wanted.take() else { return };
        if !obj.get(part.slot).same(&wanted) || wanted.as_number().is_some_and(f64::is_nan) {
            o.emit(sync::BOUNCED, &tell(&obj, part.slot));
        }
    }

    /// Gives a part's value to all others.
    fn spread(&self, o: &Obj, from: &Rc<Part>) {
        let Some(source) = from.obj.upgrade() else { return };
        let value = source.get(from.slot);
        let mut parts = self.parts.borrow().clone();
        // The property that the synchronizer is on comes last.
        if parts.len() > ON {
            parts[ON..].rotate_left(1);
        }
        let mut ignored = Vec::new();
        self.busy.set(true);
        for part in parts.into_iter().flatten() {
            if Rc::ptr_eq(&part, from) || part.is(&source, from.slot) {
                continue;
            }
            let Some(obj) = part.obj.upgrade() else { continue };
            let Ok(value) = coerce::to(o.engine(), &obj.ty().props[part.slot].ty, value.clone()) else {
                ignored.push((obj, part));
                continue;
            };
            part.wanted.replace(Some(value.clone()));
            obj.set(part.slot, value);
            if part.wanted.take().is_some() {
                ignored.push((obj, part));
            }
        }
        self.busy.set(false);
        for (obj, part) in ignored {
            o.emit(sync::IGNORED, &tell(&obj, part.slot));
        }
    }
}

fn tell(obj: &Obj, slot: Slot) -> [Value; 2] {
    [obj.clone().into(), Value::String(obj.ty().props[slot].name.str().into())]
}

impl Native for Sync {
    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        Some(self)
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            sync::SOURCE_OBJECT | sync::SOURCE_PROPERTY => {
                self.find(o, SOURCE, sync::SOURCE_OBJECT, sync::SOURCE_PROPERTY)
            }
            sync::TARGET_OBJECT | sync::TARGET_PROPERTY => {
                self.find(o, TARGET, sync::TARGET_OBJECT, sync::TARGET_PROPERTY)
            }
            _ => {}
        }
    }

    fn complete(&self, o: &Obj) {
        if let Some((target, slot)) = self.on.take() {
            self.put(o, ON, target.upgrade().map(|t| (t, slot)));
        }
        let mut first = None;
        let mut at = ALIASES;
        let own = SYNCHRONIZER.slot_count();
        for slot in own..o.ty().props.len() {
            let Some(Alias { obj, slot: Some(s), field: None }) = o.alias(slot) else { continue };
            let Some(target) = obj.upgrade() else { continue };
            self.put(o, at, Some((target, s)));
            if *o.ty().props[slot].name.str() == *"source" {
                first = Some(at);
            }
            at += 1;
        }
        let from = {
            let parts = self.parts.borrow();
            let part = |i: usize| parts.get(i).cloned().flatten();
            first.and_then(part).or_else(|| part(SOURCE)).or_else(|| part(ON))
        };
        if let Some(from) = from {
            self.spread(o, &from);
        }
    }

    fn leaving(&self, _: &Obj) {
        self.parts.take().iter().flatten().for_each(|p| p.let_go());
    }
}

impl Interceptor for Sync {
    fn attach(&self, _: &Obj, target: &Obj, slot: Slot) {
        self.on.replace(Some((target.downgrade(), slot)));
    }

    fn is_source(&self) -> bool {
        true
    }

    fn intercept(&self, _: &Obj, _: &Obj, _: Slot, _: &Value) -> bool {
        false
    }
}

pub fn register(e: &Engine) {
    e.register("Qt.labs.synchronizer", &["QtQml"], &[("Synchronizer", &SYNCHRONIZER)]);
}
