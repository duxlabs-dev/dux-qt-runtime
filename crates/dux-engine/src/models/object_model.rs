//! `ObjectModel`: rows that are the items themselves.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use psychoscript::Hold;

use crate::builtin::QT_OBJECT;
use crate::class;
use crate::error::Error;
use crate::incubate::Mode;
use crate::model::Change;
use crate::models::delegates::{Event, Instances, Listener, Listeners};
use crate::models::item_model::int;
use crate::object::Obj;
use crate::types::{Ends, Native, Slot};
use crate::value::{Late, ObjList, Value, lists_changed};

class! {
    pub OBJECT_MODEL "ObjectModel": QT_OBJECT, mod object_model {
        state: |_| Rc::new(State::default());
        default: "children";
        attached: PLACE;
        props {
            CHILDREN "children": Ty::List(""), flag::READONLY | flag::COMPUTED;
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
        }
        methods {
            "get(int)" => |o, a| {
                let i = int(a, 0);
                let all = state(o).rows.borrow();
                Ok(Value::object(usize::try_from(i).ok().and_then(|i| all.get(i)).map(|r| r.object.clone())))
            };
            "append(QObject*)" => |o, a| {
                let item = object(a, 0)?;
                insert(o, state(o).len(), item);
                Ok(Value::Undefined)
            };
            "insert(int,QObject*)" => |o, a| {
                let (at, item) = (int(a, 0), object(a, 1)?);
                match usize::try_from(at).ok().filter(|i| *i <= state(o).len()) {
                    Some(i) => insert(o, i, item),
                    None => o.warn(&format!("insert: index {at} out of range")),
                }
                Ok(Value::Undefined)
            };
            "move(int,int)(int,int,int)" => |o, a| {
                let (from, to, n) = (int(a, 0), int(a, 1), if a.len() > 2 { int(a, 2) } else { 1 });
                let len = state(o).len() as i64;
                if n <= 0 || from == to {
                    return Ok(Value::Undefined);
                }
                if from < 0 || to < 0 || from + n > len || to + n > len {
                    o.warn("move: out of range");
                } else {
                    move_rows(o, from as usize, to as usize, n as usize);
                }
                Ok(Value::Undefined)
            };
            "remove(int)(int,int)" => |o, a| {
                let (at, n) = (int(a, 0), if a.len() > 1 { int(a, 1) } else { 1 });
                let len = state(o).len() as i64;
                if at < 0 || n < 0 || at + n > len {
                    o.warn(&format!("remove: indices [{at} - {}] out of range [0 - {len}]", at + n));
                } else {
                    remove(o, at as usize, n as usize);
                }
                Ok(Value::Undefined)
            };
            "clear()" => |o, _| { remove(o, 0, state(o).len()); Ok(Value::Undefined) };
        }
    }
}

class! {
    /// Of each item: where it is.
    PLACE "QQmlObjectModelAttached": QT_OBJECT, mod place {
        kind: Kind::Abstract("");
        props { INDEX "index": Ty::Int, flag::READONLY => Def::Num(-1.0); }
    }
}

#[derive(Default)]
struct State {
    rows: RefCell<Vec<Row>>,
    listeners: Listeners,
}

struct Row {
    object: Obj,
    /// Of what a script owns, which no view may show.
    pin: Option<Hold>,
    held: Cell<u32>,
}

fn state(o: &Obj) -> &State {
    o.state().expect("an ObjectModel has its state")
}

static CHILDREN: Late = Late {
    count: Some(|o| state(o).len()),
    at: |o, i| state(o).rows.borrow().get(i).map(|r| r.object.clone()),
    ready: None,
    all: |o| state(o).rows.borrow().iter().map(|r| r.object.clone()).collect(),
};

fn object(a: &[Value], i: usize) -> Result<Obj, Error> {
    a[i].as_object().ok_or_else(|| {
        Error::new("TypeError: Passing incompatible arguments to C++ functions from JavaScript is not allowed.")
    })
}

impl State {
    fn len(&self) -> usize {
        self.rows.borrow().len()
    }

    /// Tells those from `first` on, before `end`, where they are now.
    fn renumber(&self, first: usize, end: usize) {
        let all: Vec<_> =
            self.rows.borrow().iter().take(end).enumerate().skip(first).map(|(i, r)| (i, r.object.clone())).collect();
        for (i, o) in all {
            o.attached(&PLACE).set(place::INDEX, i);
        }
    }
}

fn pin(o: &Obj, row: &Obj) -> Option<Hold> {
    if row.is_loose() { o.pin(row) } else { None }
}

fn insert(o: &Obj, at: usize, object: Obj) {
    let (s, pin) = (state(o), pin(o, &object));
    s.rows.borrow_mut().insert(at, Row { object, pin, held: Cell::new(0) });
    lists_changed();
    s.renumber(at, usize::MAX);
    s.listeners.tell(&Event::Rows(&[Change::Insert { at, count: 1 }]));
    o.announce(object_model::COUNT);
    o.announce(object_model::CHILDREN);
}

fn move_rows(o: &Obj, from: usize, to: usize, count: usize) {
    let s = state(o);
    {
        let mut rows = s.rows.borrow_mut();
        let taken: Vec<_> = rows.drain(from..from + count).collect();
        rows.splice(to..to, taken);
    }
    lists_changed();
    s.renumber(from.min(to), from.max(to) + count);
    s.listeners.tell(&Event::Rows(&[Change::Move { from, to, count }]));
    o.announce(object_model::CHILDREN);
}

fn remove(o: &Obj, at: usize, count: usize) {
    if count == 0 {
        return;
    }
    let s = state(o);
    let gone: Vec<_> = s.rows.borrow_mut().drain(at..at + count).collect();
    lists_changed();
    gone.iter().for_each(|r| r.object.attached(&PLACE).set(place::INDEX, -1.0));
    s.renumber(at, usize::MAX);
    s.listeners.tell(&Event::Rows(&[Change::Remove { at, count }]));
    o.announce(object_model::COUNT);
    o.announce(object_model::CHILDREN);
}

impl Native for State {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            object_model::COUNT => Value::from(self.len()),
            object_model::CHILDREN => Value::List(ObjList::late(o, slot, &CHILDREN)),
            _ => Value::Undefined,
        }
    }

    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        (slot == object_model::CHILDREN).then_some(&Ends::Open {
            add: |o, item| insert(o, state(o).len(), item.clone()),
            take: |o, item| {
                let at = state(o).rows.borrow().iter().rposition(|r| r.object == *item);
                at.into_iter().for_each(|at| remove(o, at, 1));
            },
        })
    }

    fn pins(&self, o: &Obj) {
        for i in 0..self.len() {
            let row = self.rows.borrow()[i].object.clone();
            let new = pin(o, &row);
            let _old = std::mem::replace(&mut self.rows.borrow_mut()[i].pin, new);
        }
    }

    fn append(&self, o: &Obj, slot: Slot, item: &Obj) -> bool {
        if slot == object_model::CHILDREN {
            insert(o, self.len(), item.clone());
        }
        slot == object_model::CHILDREN
    }

    fn as_instances(&self, o: &Obj) -> Option<Rc<dyn Instances>> {
        Some(Rc::new(Shared(o.clone())))
    }

    fn destroyed(&self, _: &Obj) {
        self.rows.take();
    }
}

struct Shared(Obj);

impl Instances for Shared {
    fn count(&self) -> usize {
        self.0.state::<State>().map_or(0, State::len)
    }

    fn object(&self, index: usize, _: Mode) -> Option<Obj> {
        let s = self.0.state::<State>()?;
        let (object, first) = {
            let rows = s.rows.borrow();
            let r = rows.get(index)?;
            (r.object.clone(), r.held.replace(r.held.get() + 1) == 0)
        };
        if first {
            s.listeners.tell(&Event::Init(index, &object));
            s.listeners.tell(&Event::Made(index, &object));
        }
        (!object.is_destroyed()).then_some(object)
    }

    fn release(&self, item: &Obj, _: bool) {
        let Some(s) = self.0.state::<State>() else { return };
        if let Some(r) = s.rows.borrow().iter().rev().find(|r| r.object == *item) {
            r.held.set(r.held.get().saturating_sub(1));
        }
    }

    fn cancel(&self, _: usize) {}

    fn index_of(&self, item: &Obj) -> Option<usize> {
        self.0.state::<State>()?.rows.borrow().iter().position(|r| r.object == *item)
    }

    fn value(&self, index: usize, role: &str) -> Value {
        self.0
            .state::<State>()
            .and_then(|s| s.rows.borrow().get(index).map(|r| r.object.clone()))
            .and_then(|o| o.get_named(role))
            .unwrap_or_default()
    }

    fn watch(&self, l: &Listener) {
        if let Some(s) = self.0.state::<State>() {
            s.listeners.add(l);
        }
    }
}
