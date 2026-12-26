//! `Package`: one delegate with an item for each of several views.

use std::cell::RefCell;
use std::rc::Rc;

use crate::atom::Atom;
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::incubate::Mode;
use crate::model::Change;
use crate::models::delegates::{Event, Instances, Listener, Listeners};
use crate::object::Obj;
use crate::types::Native;
use crate::value::Value;

class! {
    pub PACKAGE "Package": QT_OBJECT, mod package {
        default: "data";
        attached: PART;
        props { DATA "data": Ty::List(""); }
    }
}

class! {
    PART "QQuickPackageAttached": QT_OBJECT, mod part {
        kind: Kind::Abstract("");
        props { NAME "name": Ty::String; }
    }
}

class! {
    /// `parts` of a `DelegateModel`: a model for each name asked for.
    pub PARTS "QQmlDelegateModelParts": QT_OBJECT, mod parts {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Parts::default());
    }
}

class! {
    PART_MODEL "QQmlPartsModel": QT_OBJECT, mod part_model {
        kind: Kind::Abstract("");
        state: |_| Rc::new(PartModel::default());
        props { COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED; }
    }
}

#[derive(Default)]
struct Parts(RefCell<Vec<(Atom, Obj)>>);

impl Native for Parts {
    fn lookup(&self, o: &Obj, name: Atom) -> Option<Value> {
        if let Some((_, m)) = self.0.borrow().iter().find(|(n, _)| *n == name) {
            return Some(Value::Object(m.clone()));
        }
        let whole = o.parent()?.as_instances()?;
        let m = Obj::of(o.engine(), &PART_MODEL);
        m.set_parent(Some(o));
        m.state::<PartModel>()?.start(&m, name.str().into(), whole);
        self.0.borrow_mut().push((name, m.clone()));
        Some(Value::Object(m))
    }
}

/// One item out of each package.
#[derive(Default)]
struct PartModel(RefCell<Option<Rc<Part>>>);

struct Part {
    name: Rc<str>,
    whole: Rc<dyn Instances>,
    listeners: Listeners,
    listener: RefCell<Option<Listener>>,
}

impl Part {
    fn of(&self, package: &Obj) -> Option<Obj> {
        let Value::List(l) = package.get(package::DATA) else { return None };
        l.to_vec().into_iter().find(|o| o.attached_if(&PART).is_some_and(|a| *a.string(part::NAME) == *self.name))
    }

    fn package(item: &Obj) -> Option<Obj> {
        item.parent().filter(|p| p.is_class(&PACKAGE))
    }
}

impl PartModel {
    fn start(&self, o: &Obj, name: Rc<str>, whole: Rc<dyn Instances>) {
        let part = Rc::new(Part { name, whole, listeners: Listeners::default(), listener: RefCell::default() });
        let (weak, me) = (Rc::downgrade(&part), o.downgrade());
        let l: Listener = Rc::new(move |e| {
            let Some(p) = weak.upgrade() else { return };
            let tell = |package: &Obj, f: &dyn Fn(&Obj)| {
                if let Some(i) = p.of(package) {
                    f(&i);
                }
            };
            match e {
                Event::Rows(c) => {
                    p.listeners.tell(&Event::Rows(c));
                    if let Some(o) = me.upgrade()
                        && c.iter().any(|c| !matches!(c, Change::Move { .. } | Change::Data { .. }))
                    {
                        o.announce(part_model::COUNT);
                    }
                }
                Event::Init(at, o) => tell(o, &|i| p.listeners.tell(&Event::Init(*at, i))),
                Event::Made(at, o) => tell(o, &|i| p.listeners.tell(&Event::Made(*at, i))),
                Event::Leaving(o) => tell(o, &|i| p.listeners.tell(&Event::Leaving(i))),
                Event::Pooled(o) => tell(o, &|i| p.listeners.tell(&Event::Pooled(i))),
                Event::Reused(at, o) => tell(o, &|i| p.listeners.tell(&Event::Reused(*at, i))),
            }
        });
        part.whole.watch(&l);
        *part.listener.borrow_mut() = Some(l);
        *self.0.borrow_mut() = Some(part);
    }
}

impl Native for PartModel {
    fn read(&self, _: &Obj, _: crate::types::Slot) -> Value {
        Value::from(self.0.borrow().as_ref().map_or(0, |p| p.whole.count()))
    }

    fn as_instances(&self, _: &Obj) -> Option<Rc<dyn Instances>> {
        Some(self.0.borrow().clone()?)
    }

    fn destroyed(&self, _: &Obj) {
        self.0.take();
    }
}

impl Instances for Part {
    fn count(&self) -> usize {
        self.whole.count()
    }

    fn object(&self, index: usize, mode: Mode) -> Option<Obj> {
        let package = self.whole.object(index, mode)?;
        let item = self.of(&package);
        if item.is_none() {
            self.whole.release(&package, false);
        }
        item
    }

    fn release(&self, item: &Obj, reuse: bool) {
        if let Some(p) = Self::package(item) {
            self.whole.release(&p, reuse);
        }
    }

    fn cancel(&self, index: usize) {
        self.whole.cancel(index);
    }

    fn index_of(&self, item: &Obj) -> Option<usize> {
        self.whole.index_of(&Self::package(item)?)
    }

    fn value(&self, index: usize, role: &str) -> Value {
        self.whole.value(index, role)
    }

    fn drain(&self, turns: u32) {
        self.whole.drain(turns);
    }

    fn watch(&self, l: &Listener) {
        self.listeners.add(l);
    }
}
