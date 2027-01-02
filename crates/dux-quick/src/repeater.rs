//! `Repeater`: an item for each row of a model, next to itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_engine::model::Change;
use dux_engine::models::access::{Access, Shared};
use dux_engine::models::delegates::{Delegates, Event, Instances, Listener, ModelSource};
use dux_engine::{Engine, Mode, Native, Obj, Slot, Value, class};

use crate::item::{self, ITEM, is_item, parent_item, place, set_parent_item, together};

class! {
    pub REPEATER "Repeater": ITEM, mod repeater {
        state: |o| Rc::new(State::new(o));
        default: "delegate";
        props {
            MODEL "model": Ty::Var;
            DELEGATE "delegate": Ty::Component;
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            ACCESS "delegateModelAccess": Ty::Enum("DelegateModelAccess"), flag::FINAL;
        }
        signals { ADDED "itemAdded"("index", "item"); REMOVED "itemRemoved"("index", "item"); }
        methods {
            "itemAt(int)" => |o, a| {
                let i = a.first().map_or(f64::NAN, Value::number);
                let item = o.state::<State>().filter(|_| i >= 0.0)
                    .and_then(|s| s.items.borrow().get(i as usize).cloned().flatten());
                Ok(Value::object(item))
            };
        }
    }
}

/// The items it has made or shows of its model, in their order.
pub fn items(r: &Obj) -> Vec<Obj> {
    r.state::<State>().map_or_else(Vec::new, |s| s.items.borrow().iter().flatten().cloned().collect())
}

/// The item before a row.
pub fn before(r: &Obj, at: usize) -> Option<Obj> {
    with_rows(r, |all| all.iter().take(at).rev().flatten().next().cloned())?
}

/// The item after a row. Many are empty yet while they are made.
pub fn after(r: &Obj, at: usize) -> Option<Obj> {
    with_rows(r, |all| all.iter().skip(at + 1).flatten().next().cloned())?
}

/// Looks at the item of each row, which is empty where one is still being made, or is no item.
pub fn with_rows<T>(r: &Obj, f: impl FnOnce(&[Option<Obj>]) -> T) -> Option<T> {
    r.state::<State>().map(|s| f(&s.items.borrow()))
}

/// Which rows have another order: that many are now at `to`.
#[derive(Clone, Copy)]
pub struct Moved {
    pub from: usize,
    pub to: usize,
    pub count: usize,
}

/// Calls `f` when its rows have another order. There is one such listener.
pub fn on_moved(r: &Obj, f: impl Fn(&Obj, Moved) + 'static) {
    if let Some(s) = r.state::<State>() {
        s.moved.replace(Some(Rc::new(f)));
    }
}

/// Whether it shows this one.
pub fn shows(r: &Obj, item: &Obj) -> bool {
    r.state::<State>().is_some_and(|s| s.items.borrow().iter().rev().flatten().any(|i| i == item))
}

struct State {
    models: ModelSource,
    own: Delegates,
    access: Shared,
    /// By row. Empty where one is still being made, or is no item.
    items: RefCell<Vec<Option<Obj>>>,
    refused: Cell<bool>,
    moved: RefCell<Option<Rc<dyn Fn(&Obj, Moved)>>>,
}

impl State {
    fn new(o: &Obj) -> Self {
        let me = o.downgrade();
        let listener: Listener = Rc::new(move |e| {
            if let Some(o) = me.upgrade()
                && let Some(s) = o.state::<Self>()
            {
                s.heard(&o, e);
            }
        });
        let own = Delegates::new(o);
        Self {
            models: ModelSource::new(&own, listener),
            own,
            access: Shared::new(repeater::ACCESS),
            items: RefCell::default(),
            refused: Cell::new(false),
            moved: RefCell::default(),
        }
    }

    fn source(&self) -> Rc<dyn Instances> {
        self.models.get()
    }

    fn heard(&self, o: &Obj, e: &Event<'_>) {
        match e {
            // Another view of the same model may have a row made before this one hears that there is one.
            Event::Init(at, i) | Event::Made(at, i) if !self.waits_for(*at, i) => {}
            Event::Init(at, i) => {
                if i.parent().is_none() {
                    i.set_parent(Some(o));
                }
                self.init(o, *at, i);
            }
            Event::Made(at, _) => {
                if let Some(i) = self.source().object(*at, Mode::Nested) {
                    self.take(o, *at, i);
                }
            }
            Event::Rows(all) => self.rows_changed(o, all),
            Event::Leaving(_) | Event::Pooled(_) | Event::Reused(..) => {}
        }
    }

    fn waits_for(&self, at: usize, i: &Obj) -> bool {
        self.items.borrow().get(at).is_some_and(|known| known.as_ref().is_none_or(|k| k == i))
    }

    /// An item that is ready, and held.
    fn take(&self, o: &Obj, at: usize, i: Obj) {
        self.init(o, at, &i);
        if is_item(&i) {
            o.emit(repeater::ADDED, &[Value::from(at), Value::Object(i)]);
        }
    }

    /// Gives an item its place, before its bindings run.
    fn init(&self, o: &Obj, at: usize, i: &Obj) {
        if !is_item(i) {
            if !self.refused.replace(true) {
                o.obj(repeater::DELEGATE).as_ref().unwrap_or(o).warn("Delegate must be of Item type");
            }
            return;
        }
        let (before, after) = {
            let mut all = self.items.borrow_mut();
            if all.len() <= at {
                all.resize(at + 1, None);
            }
            if all[at].is_some() {
                return;
            }
            all[at] = Some(i.clone());
            let before = all[..at].iter().rev().flatten().next().cloned();
            // Only the first of all has none before it. For the others the rows after it are mostly empty yet, and many.
            let after = if before.is_none() { all[at + 1..].iter().flatten().next().cloned() } else { None };
            (before, after)
        };
        let p = parent_item(o);
        // Who listens hears of it when it is in its place.
        let listened = p.as_ref().filter(|p| p.may_be_heard(item::item::VISIBLE_CHILDREN));
        together(listened, || {
            set_parent_item(i, p.as_ref());
            match before {
                Some(b) => place(i, &b, true),
                None => place(i, after.as_ref().unwrap_or(o), false),
            }
        });
    }

    fn fill(&self, o: &Obj, from: usize, count: usize) {
        together(parent_item(o).filter(|_| count > 1).as_ref(), || {
            for i in from..from + count {
                if let Some(item) = self.source().object(i, Mode::Nested) {
                    // One that existed before isn't told of again.
                    if self.items.borrow().get(i).is_some_and(Option::is_none) {
                        self.take(o, i, item);
                    } else {
                        self.source().release(&item, false);
                    }
                }
            }
        });
    }

    fn clear(&self, o: &Obj) {
        let all = self.items.borrow().clone();
        for (at, i) in all.iter().enumerate().rev() {
            if let Some(i) = i {
                o.emit(repeater::REMOVED, &[Value::from(at), Value::Object(i.clone())]);
                self.source().release(i, false);
            } else {
                self.source().cancel(at);
            }
        }
        // They leave from the front, which a `StackLayout` shows.
        let p = all.iter().flatten().find_map(parent_item);
        together(p.as_ref(), || {
            for i in all.iter().flatten().filter(|i| !i.is_destroyed()) {
                set_parent_item(i, None)
            }
        });
        self.items.borrow_mut().clear();
    }

    fn let_go(&self, i: &Obj) {
        self.source().release(i, false);
        if !i.is_destroyed() {
            set_parent_item(i, None);
        }
    }

    fn regenerate(&self, o: &Obj) {
        if !o.is_complete() {
            return;
        }
        self.clear(o);
        if parent_item(o).is_none() {
            return;
        }
        let n = self.source().count();
        self.items.borrow_mut().resize(n, None);
        self.fill(o, 0, n);
    }

    fn rows_changed(&self, o: &Obj, all: &[Change]) {
        if !o.is_complete() {
            return;
        }
        let before = self.items.borrow().len();
        if before == 0 && self.source().count() == 0 {
            return;
        }
        for c in all {
            match *c {
                Change::Reset => {
                    self.regenerate(o);
                    o.announce(repeater::COUNT);
                    return;
                }
                Change::Data { .. } => {}
                Change::Remove { at, count } => self.remove(o, at, count),
                Change::Insert { at, count } => {
                    {
                        let mut all = self.items.borrow_mut();
                        let at = at.min(all.len());
                        all.splice(at..at, std::iter::repeat_n(None, count));
                    }
                    self.fill(o, at, count);
                }
                Change::Move { from, to, count } => {
                    self.move_items(from, to, count);
                    let moved = self.moved.borrow().clone();
                    if let Some(f) = moved {
                        f(o, Moved { from, to, count })
                    }
                }
            }
        }
        if self.items.borrow().len() != before {
            o.announce(repeater::COUNT);
        }
    }

    fn remove(&self, o: &Obj, at: usize, count: usize) {
        let p = self.items.borrow().get(at).and_then(|i| parent_item(i.as_ref()?));
        together(p.as_ref(), || {
            for _ in 0..count {
                let gone = {
                    let mut all = self.items.borrow_mut();
                    if at < all.len() { all.remove(at) } else { None }
                };
                o.emit(repeater::REMOVED, &[Value::from(at), Value::object(gone.clone())]);
                if let Some(i) = gone {
                    self.let_go(&i);
                }
            }
        });
    }

    fn move_items(&self, from: usize, to: usize, count: usize) {
        let (moved, next, last) = {
            let mut all = self.items.borrow_mut();
            if from + count > all.len() || to + count > all.len() {
                return;
            }
            let taken: Vec<_> = all.drain(from..from + count).collect();
            let moved: Vec<_> = taken.iter().flatten().cloned().collect();
            all.splice(to..to, taken);
            let next = all[to + count..].iter().flatten().next().cloned();
            (moved, next, all[..to].iter().rev().flatten().next().cloned())
        };
        // Those moved go back between their new neighbours.
        if let Some(next) = next {
            moved.iter().for_each(|i| place(i, &next, false));
        } else if let Some(last) = last {
            moved.iter().rev().for_each(|i| place(i, &last, true));
        }
    }

    fn take_model(&self, o: &Obj) {
        let v = o.get(repeater::MODEL);
        self.access.follow(o, &v, &self.own);
        self.models.take(&v);
    }

    fn take_delegate(&self, o: &Obj) {
        let n = self.items.borrow().len();
        self.own.set_delegate(o.obj(repeater::DELEGATE));
        self.refused.set(false);
        // Qt's model leaves all its rows and enters them again, and then the view starts over.
        self.remove(o, 0, n);
        if n > 0 {
            o.announce(repeater::COUNT);
        }
        let count = self.source().count();
        if count > 0 {
            self.items.borrow_mut().resize(count, None);
            self.fill(o, 0, count);
        }
        if count > 0 || n > 0 {
            o.announce(repeater::COUNT);
        }
    }
}

impl Native for State {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == item::item::PARENT {
            self.regenerate(o);
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == repeater::ACCESS {
            if self.access.write(o, &o.get(repeater::MODEL), &value) && o.is_complete() {
                self.clear(o);
                self.own.set_access(Access::of(&value));
                self.regenerate(o);
            }
            return None;
        }
        if slot == repeater::MODEL && !o.is_complete() && !o.get(slot).same(&value) {
            o.set_quiet(slot, value);
            // Another view may have the model make its items before this one is complete.
            if o.obj(slot).is_some_and(|m| m.as_instances().is_some()) {
                self.take_model(o);
            }
            o.announce(slot);
            o.announce(repeater::COUNT);
            return None;
        }
        let same = || slot != repeater::MODEL && o.get(slot).same(&value);
        if !o.is_complete() || !matches!(slot, repeater::MODEL | repeater::DELEGATE) || same() {
            return Some(value);
        }
        if slot == repeater::MODEL {
            if self.own.has_equal(&o.get(slot), &value) {
                return None;
            }
            self.clear(o);
            o.set_quiet(slot, value);
            self.take_model(o);
            self.regenerate(o);
            o.announce(slot);
            o.announce(repeater::COUNT);
        } else {
            o.set_quiet(slot, value);
            self.take_delegate(o);
            o.announce(slot);
            self.regenerate(o);
        }
        None
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        if slot == repeater::COUNT { Value::from(self.source().count()) } else { Value::Undefined }
    }

    fn complete(&self, o: &Obj) {
        self.own.set_delegate(o.obj(repeater::DELEGATE));
        if !o.obj(repeater::MODEL).is_some_and(|m| m.as_instances().is_some()) {
            self.take_model(o);
        }
        self.regenerate(o);
        if self.source().count() > 0 {
            o.announce(repeater::COUNT);
        }
    }

    fn destroyed(&self, _: &Obj) {
        self.items.take();
        self.own.clear();
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Repeater", &REPEATER)]);
}

#[test]
fn connections_do_not_run_in_an_ended_component() {
    let o = crate::fixture::create(
        "import QtQuick\nItem {
        id: root
        property int revisions: 0
        Connections { target: rep; function onItemRemoved(index, item) { root.revisions++ } }
        Repeater { id: rep; model: 2; Item {} }
        Component.onCompleted: rep.model = 1
    }",
    );
    assert_eq!(o.get_named("revisions").unwrap().number(), 2.);
}
