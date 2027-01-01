//! Delegates for the rows of a model: made, reused and told of changes for `Repeater`, `Instantiator` and the views.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

use rustc_hash::FxHashMap;

use crate::atom::{Atom, known};
use crate::binding::{Batch, Binding};
use crate::builtin;
use crate::class;
use crate::create::Making;
use crate::engine::Engine;
use crate::error::Error;
use crate::incubate::{Incubator, Mode};
use crate::model::{Change, Model, Watcher};
use crate::models::access::Access;
use crate::models::chooser::{self, choose, is_chooser};
use crate::object::{Alias, Ending, Obj, WeakObj};
use crate::types::{Def, Native, PropInfo, PropTy, SigId, Slot, Ty, Type, flag};
use crate::value::{ObjList, Value, position_from_ends};

/// What a view hears from where it gets its items.
pub enum Event<'a> {
    /// The rows changed, and the items' indexes with them. The view lets go of the items it needs no more.
    Rows(&'a [Change]),
    /// An item exists and nothing in it ran yet: the time to give it a parent.
    Init(usize, &'a Obj),
    /// It is ready. It goes again unless the view asks for it by [`Instances::object`].
    Made(usize, &'a Obj),
    /// It is about to be destroyed.
    Leaving(&'a Obj),
    Pooled(&'a Obj),
    Reused(usize, &'a Obj),
}

pub type Listener = Rc<dyn Fn(&Event<'_>)>;
type WeakListener = Weak<dyn Fn(&Event<'_>)>;

/// What makes a view's items: a model and a delegate, an `ObjectModel`, a `DelegateModel`.
pub trait Instances {
    fn count(&self) -> usize;
    /// The item of a row, made when there is none. It stays until as many calls of [`Self::release`]. `None` when it
    /// can't be made, or is still being made: [`Event::Made`] follows then.
    fn object(&self, index: usize, mode: Mode) -> Option<Obj>;
    /// With `reuse` it may be kept for another row, until [`Self::drain`] finds it too old.
    fn release(&self, item: &Obj, reuse: bool);
    /// Stops making an item.
    fn cancel(&self, index: usize);
    fn index_of(&self, item: &Obj) -> Option<usize>;
    /// What the row has under a name, for sections and the like.
    fn value(&self, index: usize, role: &str) -> Value;
    /// The model's own delegate.
    fn delegate(&self) -> Option<Obj> {
        None
    }
    /// A view was given another delegate, and the model is one that makes the items.
    fn set_delegate(&self, _: Option<Obj>) {}
    /// Destroys pooled items that nobody took in the last `turns` calls.
    fn drain(&self, _turns: u32) {}
    /// Calls `l` for as long as the caller keeps it.
    fn watch(&self, l: &Listener);
}

#[derive(Default)]
pub struct Listeners(RefCell<Vec<WeakListener>>);

impl Listeners {
    pub fn add(&self, l: &Listener) {
        let new = Rc::downgrade(l);
        let mut all = self.0.borrow_mut();
        if !all.iter().any(|l| l.ptr_eq(&new)) {
            all.push(new);
        }
    }

    pub fn tell(&self, e: &Event<'_>) {
        self.0.borrow_mut().retain(|l| l.strong_count() > 0);
        let all: smallvec::SmallVec<[_; 2]> = self.0.borrow().iter().cloned().collect();
        // One that is told first can end another's listening.
        all.iter().filter_map(Weak::upgrade).for_each(|l| l(e));
    }
}

/// Where a view's items come from: its own delegates, or a model that has or makes them itself. That one is only heard
/// while the view shows it.
pub struct ModelSource {
    own: Delegates,
    listener: Listener,
    shown: RefCell<Rc<dyn Instances>>,
    heard: RefCell<Option<(Obj, Listener)>>,
}

impl ModelSource {
    pub fn new(own: &Delegates, listener: Listener) -> Self {
        own.watch(&listener);
        Self { own: own.clone(), listener, shown: RefCell::new(Rc::new(own.clone())), heard: RefCell::default() }
    }

    pub fn get(&self) -> Rc<dyn Instances> {
        self.shown.borrow().clone()
    }

    /// The view has let go of the items of the last model before. Returns the new one if it isn't `own`.
    pub fn take(&self, model: &Value) -> Option<Rc<dyn Instances>> {
        let shared = model.as_object().and_then(|m| Some((m.as_instances()?, m)));
        let Some((shown, model)) = shared else {
            self.own.set_model(model);
            self.heard.take();
            self.shown.replace(Rc::new(self.own.clone()));
            return None;
        };
        self.own.set_model(&Value::Null);
        // A view that takes the same one again keeps its turn among the listeners.
        let same = self.heard.take().filter(|(m, _)| *m == model);
        let listener = same.map_or_else(|| forward(&self.listener), |(_, l)| l);
        shown.watch(&listener);
        self.heard.replace(Some((model, listener)));
        self.shown.replace(shown.clone());
        Some(shown)
    }
}

fn forward(l: &Listener) -> Listener {
    let l = l.clone();
    Rc::new(move |e| l(e))
}

/// What a `model` property was given.
#[derive(Clone)]
enum Rows {
    Count(usize),
    Values(Rc<Vec<Value>>),
    Objects(Rc<Vec<Obj>>),
    Model(Obj),
}

impl Rows {
    fn of(e: &Engine, v: &Value) -> Result<Self, Error> {
        let whole = |n: f64| {
            let n = n.round();
            if n < 0.0 {
                // Qt doesn't say whose.
                e.warn(&Error::new(format!("Model size of {n} is less than 0")));
            }
            Self::Count(n.max(0.0) as usize)
        };
        Ok(match v {
            Value::Number(n) => whole(*n),
            Value::Bool(b) => Self::Count(usize::from(*b)),
            Value::String(s) => match s.trim().parse::<i32>() {
                Ok(n) => whole(f64::from(n)),
                Err(_) => Self::Values(Rc::new(s.chars().map(|c| Value::str(c.to_string())).collect())),
            },
            Value::Array(a) => Self::Values(a.clone()),
            Value::List(l) => Self::Objects(Rc::new(l.to_vec())),
            Value::Object(o) if o.as_model().is_some() => Self::Model(o.clone()),
            Value::Object(o) => Self::Objects(Rc::new(vec![o.clone()])),
            Value::Js(_) if e.js().is_function(v) => {
                return Err(Error::new("Error: Cannot assign JavaScript function to QVariant"));
            }
            Value::Js(r) => match e.js().unpack(r, Ty::Array) {
                Some(Value::Array(a)) => Self::Values(a),
                _ => Self::Count(0),
            },
            _ => Self::Count(0),
        })
    }

    fn count(&self) -> usize {
        match self {
            Self::Count(n) => *n,
            Self::Values(v) => v.len(),
            Self::Objects(o) => o.len(),
            Self::Model(o) => o.as_model().map_or(0, Model::count),
        }
    }
}

/// Whether code can change the value while it stays the same one.
pub(crate) fn is_open(v: &Value) -> bool {
    matches!(v, Value::Js(_) | Value::Array(_))
}

/// The delegates of one model. Clones are the same.
#[derive(Clone)]
pub struct Delegates(Rc<Inner>);

struct Inner {
    retire: fn(&Obj),
    /// The print of a model that is a JavaScript value, when it was set: code can change the value itself later.
    given: Cell<Option<u64>>,
    /// That of the model that was compared last and will be set next.
    next: Cell<Option<u64>>,
    /// The view: where messages point, and whose life this one shares.
    owner: WeakObj,
    rows: RefCell<Rows>,
    delegate: RefCell<Option<Obj>>,
    access: Cell<Access>,
    /// By their made up row numbers.
    loose: RefCell<FxHashMap<usize, Loose>>,
    made: Cell<usize>,
    items: RefCell<Vec<Rc<Item>>>,
    /// None of the items has a row above this one, see [`mark`]. A repeater asks for each new row before there is an
    /// item, and needn't look through all others then.
    top: Cell<u32>,
    /// The items get their new rows one after the other, and two can have the same one meanwhile.
    shifting: Cell<bool>,
    /// A handler had an item made while they did.
    added: Cell<bool>,
    /// Two items have the same row since then. It belongs to the one made first.
    shared: Cell<bool>,
    pool: RefCell<Vec<Rc<Item>>>,
    /// Those whose handlers for the end run. They follow the model until then.
    ending: RefCell<Vec<Rc<Item>>>,
    /// By the type of the row's object, or one for all.
    names: RefCell<Vec<Names>>,
    roles: RefCell<Vec<Rc<Roles>>>,
    listeners: Listeners,
    watcher: RefCell<Option<Watcher>>,
    /// Of the property a list of objects is from.
    list: RefCell<Option<(WeakObj, u64)>>,
    /// Told of when the delegate is a chooser.
    chooser: RefCell<Option<(WeakObj, u64)>>,
}

/// The type of a row's object, and the names that delegates get for one.
type Names = (Option<Rc<Type>>, Rc<Type>, Option<Atom>);

/// A row as [`Inner::top`] has it: made up ones are all the same there.
fn mark(row: usize) -> u32 {
    u32::try_from(row).unwrap_or(u32::MAX)
}

struct Item {
    index: Cell<Option<usize>>,
    /// Holds the names the delegate gets.
    row: Obj,
    /// The component it was made from.
    from: Obj,
    object: RefCell<Option<Obj>>,
    making: RefCell<Option<Incubator>>,
    held: Cell<u32>,
    pooled: Cell<u32>,
}

class! {
    /// The names a delegate gets for its row. The model's own follow as properties of a type derived from this one.
    ROW "QQmlDMCachedModelData": builtin::QT_OBJECT, mod row {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Row::default());
        props {
            INDEX "index": Ty::Int, flag::READONLY;
            ROW "row": Ty::Int, flag::READONLY;
            COLUMN "column": Ty::Int, flag::READONLY;
            MODEL "model": Ty::Var, flag::READONLY | flag::COMPUTED | flag::CONSTANT;
        }
    }
}

// The built-in coordinates are properties of model, not bare context
// names. A real role (including TableView's coordinates) has its own slot.
pub(crate) fn context_member(o: &Obj, name: Atom) -> Option<crate::types::Member> {
    let m = o.member(name)?;
    if matches!(m, crate::types::Member::Prop(row::ROW | row::COLUMN)) && o.is_class(&ROW) {
        return None;
    }
    Some(m)
}

/// A delegate row has a closed set of roles. An unknown lower-case
/// name can only come from its JS wrapper or a prototype.
pub(crate) fn is_row(o: &Obj) -> bool {
    o.is_class(&ROW)
}

const FIRST_NAME: Slot = ROW.slot_count();

#[derive(Default)]
struct Row {
    source: RefCell<Weak<Inner>>,
    // A one-role model keeps this meaning of modelData if more roles arrive.
    single: Cell<Option<Atom>>,
    links: OnceCell<Weak<RoleLinks>>,
    /// For a row that isn't in the model.
    loose: RefCell<Option<Loose>>,
}

type Loose = Rc<RefCell<FxHashMap<Atom, Value>>>;

/// Rows from here on aren't in the model: `DelegateModelGroup.insert` made them.
pub(crate) const LOOSE: usize = usize::MAX / 2;

pub(crate) fn is_loose(row: usize) -> bool {
    row >= LOOSE
}

impl Row {
    fn update(&self, slot: Slot) {
        if let Some(links) = self.links.get().and_then(Weak::upgrade) {
            links.update(self, slot);
        }
    }

    fn model(&self) -> Option<Obj> {
        match &*self.source.borrow().upgrade()?.rows.borrow() {
            Rows::Model(m) => Some(m.clone()),
            _ => None,
        }
    }
}

fn index_of(row: &Obj) -> Option<usize> {
    let i = row.untracked_number(row::INDEX).unwrap_or(-1.);
    (i >= 0.0).then_some(i as usize)
}

impl Native for Row {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot == row::MODEL {
            return Value::Object(o.clone());
        }
        let name = o.ty().props[slot].name;
        if let Some(l) = &*self.loose.borrow() {
            return l.borrow().get(&name).cloned().unwrap_or_default();
        }
        let (Some(m), Some(i)) = (self.model(), index_of(o)) else { return Value::Undefined };
        let (position, name) = match (name, self.single.get()) {
            (known::MODEL_DATA, Some(role)) => (0, role),
            _ => (slot - FIRST_NAME, name),
        };
        m.as_model().filter(|m| i < m.count()).map_or(Value::Undefined, |m| m.delegate_data(i, position, name))
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        // Stored coordinates and modelData change on reuse. Computed roles
        // are delivered by data_changed in the model's notification order.
        if !o.ty().brief(slot).has(flag::COMPUTED) {
            self.update(slot);
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if !o.ty().brief(slot).has(flag::COMPUTED) {
            return Some(value);
        }
        let loose = self.loose.borrow().clone();
        if let Some(l) = loose {
            let old = l.borrow_mut().insert(o.ty().props[slot].name, value.clone());
            if !old.is_some_and(|v| v.same(&value)) {
                self.update(slot);
                o.announce(slot);
            }
        } else if let (Some(m), Some(i)) = (self.model(), index_of(o)) {
            let name = o.ty().props[slot].name;
            let name = if name == known::MODEL_DATA { self.single.get().unwrap_or(name) } else { name };
            m.as_model().map(|m| m.set_data(i, name, value));
        }
        None
    }
}

impl Delegates {
    pub fn new(owner: &Obj) -> Self {
        Self::with_retirement(owner, |row| row.retire_as(Ending::Row))
    }

    /// A visual view can schedule disposal after presenting its next frame.
    pub fn with_retirement(owner: &Obj, retire: fn(&Obj)) -> Self {
        Self(Rc::new(Inner {
            retire,
            given: Cell::default(),
            next: Cell::default(),
            owner: owner.downgrade(),
            rows: RefCell::new(Rows::Count(0)),
            delegate: RefCell::default(),
            access: Cell::default(),
            loose: RefCell::default(),
            made: Cell::new(LOOSE),
            items: RefCell::default(),
            top: Cell::default(),
            shifting: Cell::default(),
            added: Cell::default(),
            shared: Cell::default(),
            pool: RefCell::default(),
            ending: RefCell::default(),
            names: RefCell::default(),
            roles: RefCell::default(),
            listeners: Listeners::default(),
            watcher: RefCell::default(),
            list: RefCell::default(),
            chooser: RefCell::default(),
        }))
    }

    /// Whether a model equals the one that was set, as that was then. As in Qt, a view then keeps what it has.
    pub fn has_equal(&self, old: &Value, new: &Value) -> bool {
        let print = |v: &Value| self.0.owner.upgrade().and_then(|o| o.engine().untracked(|| o.engine().js().print(v)));
        if is_open(new) {
            let now = print(new);
            self.0.next.set(now);
            return now.is_some() && now == self.0.given.get();
        }
        let single = |v: &Value| matches!(v, Value::Bool(_) | Value::Number(_) | Value::String(_));
        old.same(new) || (single(old) && single(new) && print(new).is_some_and(|now| Some(now) == print(old)))
    }

    /// The view has let go of the items of the old rows before.
    pub fn set_model(&self, v: &Value) {
        let Some(owner) = self.0.owner.upgrade() else { return };
        self.stop_watching();
        self.drain(0);
        let print = || owner.engine().untracked(|| owner.engine().js().print(v));
        self.0.given.set(if is_open(v) { self.0.next.take().or_else(print) } else { None });
        let rows = Rows::of(owner.engine(), v).unwrap_or_else(|e| {
            owner.warn(&e.message);
            Rows::Count(0)
        });
        self.0.names.take();
        self.0.roles.borrow_mut().clear();
        let me = Rc::downgrade(&self.0);
        if let Rows::Model(m) = &rows {
            let w: Watcher = Rc::new(move |c| {
                if let Some(me) = me.upgrade() {
                    Self(me).model_changed(c);
                }
            });
            if let Some(m) = m.as_model() {
                m.watch(&w);
            }
            *self.0.watcher.borrow_mut() = Some(w);
        } else if let Value::List(l) = v {
            self.watch_list(l);
        }
        *self.0.rows.borrow_mut() = rows;
    }

    /// Appends to a `property list<Item>` show in the view.
    fn watch_list(&self, l: &ObjList) {
        let Some(o) = l.owner() else { return };
        // One that was put together for who read it says nothing of later ones.
        if !o.engine().untracked(|| matches!(o.get(l.slot()), Value::List(now) if now.same(l))) {
            return;
        }
        let (me, l2) = (Rc::downgrade(&self.0), l.clone());
        let id = o.on(SigId::changed(l.slot()), move |_, _| {
            let Some(me) = me.upgrade() else { return };
            *me.rows.borrow_mut() = Rows::Objects(Rc::new(l2.to_vec()));
            Self(me).model_changed(&Change::Reset);
        });
        *self.0.list.borrow_mut() = Some((o.downgrade(), id));
    }

    fn stop_watching(&self) {
        self.0.watcher.take();
        if let Some((o, id)) = self.0.list.take() {
            o.disconnect(id);
        }
    }

    fn leave_chooser(&self) {
        if let Some((o, id)) = self.0.chooser.take() {
            o.disconnect(id);
        }
    }

    pub fn delegate(&self) -> Option<Obj> {
        self.0.delegate.borrow().clone()
    }

    pub fn set_delegate(&self, d: Option<Obj>) {
        self.leave_chooser();
        if let Some(c) = d.as_ref().filter(|d| is_chooser(d)) {
            let me = Rc::downgrade(&self.0);
            let id = c.on(chooser::CHANGED, move |_, _| {
                if let Some(me) = me.upgrade() {
                    Self(me).start_over();
                }
            });
            *self.0.chooser.borrow_mut() = Some((c.downgrade(), id));
        }
        self.0.roles.borrow_mut().clear();
        *self.0.delegate.borrow_mut() = d;
        self.forget_rows();
    }

    /// The view makes its items again.
    pub fn set_access(&self, a: Access) {
        if self.0.access.replace(a) != a {
            self.0.names.take();
            self.0.roles.borrow_mut().clear();
            self.forget_rows();
        }
    }

    /// The items there are belong to no row any more.
    fn forget_rows(&self) {
        let all = self.0.items.borrow().clone();
        all.iter().for_each(|i| i.set_index(None));
        self.drain(0);
    }

    /// The items of the model's rows are about to go.
    pub(crate) fn leave_model(&self) {
        let all = self.0.items.borrow().clone();
        all.iter().filter(|i| i.index.get().is_some_and(|i| !is_loose(i))).for_each(|i| i.set_index(None));
    }

    /// Any row may need another delegate.
    fn start_over(&self) {
        self.forget_rows();
        let count = self.count();
        if count > 0 {
            self.0.listeners.tell(&Event::Rows(&[Change::Remove { at: 0, count }, Change::Insert { at: 0, count }]));
        }
    }

    /// Rows whose deciding role changed leave and come back.
    fn replace(&self, at: usize, count: usize) {
        let all = self.0.items.borrow().clone();
        let range = at..at + count;
        all.iter().filter(|i| i.index.get().is_some_and(|i| range.contains(&i))).for_each(|i| i.set_index(None));
        self.0.listeners.tell(&Event::Rows(&[Change::Remove { at, count }, Change::Insert { at, count }]));
    }

    /// The names a delegate can use, for a row whose type is `object`'s where rows are objects.
    fn names(&self, engine: &Engine, object: Option<&Obj>) -> (Rc<Type>, Option<Atom>) {
        let of = object.map(|o| o.ty().clone());
        let same = |t: &Option<Rc<Type>>| match (t, &of) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if let Some((_, t, single)) = self.0.names.borrow().iter().find(|(t, ..)| same(t)) {
            return (t.clone(), *single);
        }
        let prop = |name, flags| PropInfo { name, ty: PropTy::Native(Ty::Var), default: &Def::Zero, flags };
        // Repeaters over column arrays all expose the same names. Reuse
        // only the type, with fresh storage and modelData on every row.
        if of.is_none() && !matches!(&*self.0.rows.borrow(), Rows::Model(_)) {
            struct Simple(Rc<Type>);
            let shared = engine.provided_or(|| {
                let base = engine.native_type(&ROW);
                let mut t = Type::derived(base.name, Some(base), &ROW);
                t.add_prop(prop(known::MODEL_DATA, 0));
                Simple(Rc::new(t))
            });
            self.0.names.borrow_mut().push((None, shared.0.clone(), None));
            return (shared.0.clone(), None);
        }
        let base = engine.native_type(&ROW);
        let mut t = Type::derived(base.name, Some(base), &ROW);
        let mut single = None;
        match &*self.0.rows.borrow() {
            Rows::Model(m) => {
                let role = match self.0.access.get() {
                    Access::ReadOnly => flag::COMPUTED | flag::READONLY,
                    _ => flag::COMPUTED,
                };
                let roles = m.as_model().map(Model::roles).unwrap_or_default();
                for r in &roles {
                    t.add_prop(prop(*r, role));
                }
                // A model of one role gives it under both names.
                if roles.len() <= 1 && !roles.contains(&known::MODEL_DATA) {
                    single = roles.first().copied();
                    t.add_prop(prop(known::MODEL_DATA, role));
                }
                t.add_prop(prop(known::HAS_MODEL_CHILDREN, flag::COMPUTED | flag::READONLY));
            }
            Rows::Count(_) | Rows::Values(_) | Rows::Objects(_) => {
                t.add_prop(prop(known::MODEL_DATA, 0));
            }
        }
        if let Some(o) = object {
            for p in o.ty().props.iter().filter(|p| p.name != known::OBJECT_NAME) {
                if t.member(p.name).is_none() {
                    t.add_prop(prop(p.name, flag::ALIAS | (p.flags & flag::READONLY)));
                }
            }
        }
        let t = Rc::new(t);
        self.0.names.borrow_mut().push((of, t.clone(), single));
        (t, single)
    }

    fn row(&self, engine: &Engine, index: usize) -> Obj {
        let rows = self.0.rows.borrow().clone();
        let loose = self.0.loose.borrow().get(&index).cloned();
        let object = if let Rows::Objects(o) = &rows { o.get(index).cloned() } else { None };
        let (ty, single) = self.names(engine, object.as_ref());
        let row = Obj::new(engine, ty.clone(), None);
        if let Some(s) = row.state::<Row>() {
            s.single.set(single);
            *s.source.borrow_mut() = Rc::downgrade(&self.0);
            s.loose.borrow_mut().clone_from(&loose);
        }
        if let Some(values) = loose {
            row.set_quiet(row::INDEX, -1.0);
            row.set_quiet(row::ROW, -1.0);
            if !matches!(rows, Rows::Model(_)) {
                row.set_quiet(FIRST_NAME, values.borrow().get(&known::MODEL_DATA).cloned().unwrap_or_default());
            }
            row.mark_complete();
            return row;
        }
        row.set_quiet(row::INDEX, index);
        row.set_quiet(row::ROW, index);
        let data = match &rows {
            Rows::Count(_) => Value::from(index),
            Rows::Values(v) => match v.get(index) {
                // Its own copy, as Qt makes one.
                Some(Value::Js(r)) => engine.js().copy(r),
                v => v.cloned().unwrap_or_default(),
            },
            Rows::Objects(_) => Value::object(object.clone()),
            Rows::Model(_) => Value::Undefined,
        };
        if !matches!(rows, Rows::Model(_)) {
            row.set_quiet(FIRST_NAME, data);
        }
        if let Some(o) = object {
            for (slot, p) in ty.props.iter().enumerate().skip(FIRST_NAME).filter(|(_, p)| p.has(flag::ALIAS)) {
                if let Some(s) = o.ty().slot(p.name) {
                    row.set_alias(slot, Alias { obj: o.downgrade(), slot: Some(s), field: None });
                }
            }
        }
        row.mark_complete();
        row
    }

    /// A row with values of its own, for the names in `given` that the model has too.
    pub(crate) fn add_loose(&self, given: &Value) -> Option<usize> {
        let o = self.0.owner.upgrade()?;
        let Value::Js(r) = given else { return None };
        let (names, _) = self.names(o.engine(), None);
        let values = names.props.iter().skip(FIRST_NAME).map(|p| (p.name, o.engine().js().get(r, p.name.str())));
        let values: FxHashMap<_, _> = values.filter(|(_, v)| !matches!(v, Value::Undefined)).collect();
        let row = self.0.made.replace(self.0.made.get() + 1);
        self.0.loose.borrow_mut().insert(row, Rc::new(RefCell::new(values)));
        Some(row)
    }

    pub(crate) fn drop_loose(&self, row: usize) {
        self.0.loose.borrow_mut().remove(&row);
    }

    /// The item of the row `from`, which isn't in the model, becomes that of `to`, which is.
    pub(crate) fn resolve(&self, from: usize, to: usize) {
        self.drop_loose(from);
        if let Some(old) = self.item_at(to) {
            old.index.set(None);
        }
        let Some(i) = self.item_at(from) else { return };
        if let Some(s) = i.row.state::<Row>() {
            s.loose.take();
        }
        self.reaches(to);
        i.set_index(Some(to));
        if !matches!(&*self.0.rows.borrow(), Rows::Model(_)) {
            i.take_values(&self.row(i.row.engine(), to));
        }
        i.data_changed(&[]);
    }

    /// The names a delegate of a row has or would have.
    pub(crate) fn row_of(&self, index: usize) -> Option<Obj> {
        match self.item_at(index) {
            Some(i) => Some(i.row.clone()),
            None => Some(self.row(self.0.owner.upgrade()?.engine(), index)),
        }
    }

    pub(crate) fn rows(&self) -> usize {
        self.0.rows.borrow().count()
    }

    fn item_at(&self, index: usize) -> Option<Rc<Item>> {
        if mark(index) > self.0.top.get() {
            return None;
        }
        let fits = |i: &Item| i.index.get() == Some(index);
        if self.0.shifting.get() || self.0.shared.get() {
            // The one made first, which is mostly the one that has its new row.
            return self.0.items.borrow().iter().find(|i| fits(i)).cloned();
        }
        self.find(fits)
    }

    fn item_of(&self, o: &Obj) -> Option<Rc<Item>> {
        self.find(|i| i.object.borrow().as_ref() == Some(o))
    }

    fn find(&self, fits: impl Fn(&Item) -> bool) -> Option<Rc<Item>> {
        let all = self.0.items.borrow();
        position_from_ends(&all, |i| fits(i)).map(|at| all[at].clone())
    }

    /// An item is about to have this row.
    fn reaches(&self, row: usize) {
        self.0.top.set(self.0.top.get().max(mark(row)));
    }

    fn add(&self, i: &Rc<Item>, row: usize) {
        self.reaches(row);
        if self.0.shifting.get() {
            self.0.added.set(true);
        }
        self.0.items.borrow_mut().push(i.clone());
    }

    fn take_out(&self, i: &Rc<Item>) {
        let mut all = self.0.items.borrow_mut();
        if let Some(at) = position_from_ends(&all, |o| Rc::ptr_eq(o, i)) {
            all.remove(at);
            if all.is_empty() {
                self.0.top.set(0);
                self.0.shared.set(false);
            }
        }
    }

    fn shares_a_row(&self) -> bool {
        let mut rows: Vec<_> = self.0.items.borrow().iter().filter_map(|i| i.index.get()).collect();
        rows.sort_unstable();
        rows.windows(2).any(|r| r[0] == r[1])
    }

    /// The object of a row that has one, without making or holding it.
    pub fn existing(&self, index: usize) -> Option<Obj> {
        self.item_at(index)?.object.borrow().clone()
    }

    fn make(&self, index: usize, mode: Mode) -> Option<Rc<Item>> {
        let owner = self.0.owner.upgrade()?;
        let engine = owner.engine().clone();
        let delegate = self.delegate()?;
        let from = choose(&delegate, index, &|role| self.value(index, role))?;
        if !is_loose(index)
            && let Some(i) = self.take_pooled(&from, index)
        {
            return Some(i);
        }
        // A reused delegate already owns its row. In particular a pooled
        // model item needs only the new index and role notifications.
        let row = self.row(&engine, index);
        let item = Rc::new(Item {
            index: Cell::new(Some(index)),
            row,
            from,
            object: RefCell::default(),
            making: RefCell::default(),
            held: Cell::new(1),
            pooled: Cell::new(0),
        });
        self.add(&item, index);
        let (weak, i2) = (Rc::downgrade(&self.0), item.clone());
        let start = move || {
            let me = weak.upgrade().map(Self).ok_or_else(|| Error::new("The view is gone"))?;
            let mut m = builtin::begin(&i2.from, None, Some(&i2.row))?;
            m.root().own(i2.row.clone());
            me.supply(&mut m, &i2.row)?;
            if let Some(at) = i2.index.get() {
                me.0.listeners.tell(&Event::Init(at, m.root()));
            }
            Ok(m)
        };
        let (weak, i2) = (Rc::downgrade(&self.0), item.clone());
        let done = move |r| {
            let Some(me) = weak.upgrade().map(Self) else { return };
            i2.making.take();
            match r {
                Ok(o) => {
                    *i2.object.borrow_mut() = Some(o);
                    // Held while it is told of.
                    i2.held.set(i2.held.get() + 1);
                    me.told(&i2);
                }
                Err(e) => {
                    me.take_out(&i2);
                    if let Some(o) = me.0.owner.upgrade() {
                        i2.from.note("Cannot create delegate");
                        o.engine().warn(&e);
                    }
                }
            }
        };
        if let Some(making) = engine.incubate_item(mode, start, done) {
            if mode == Mode::Nested {
                making.mark_delegate();
            }
            *item.making.borrow_mut() = Some(making);
        }
        Some(item)
    }

    fn supply(&self, m: &mut Making, row: &Obj) -> Result<(), Error> {
        let access = self.0.access.get();
        if access != Access::Qt5ReadWrite {
            return fill_required(m, row, access);
        }
        let cached = self.0.roles.borrow().iter().find(|p| p.matches(m, row)).cloned();
        let plan = match cached {
            Some(p) => p,
            _ => {
                let Some(p) = Roles::plan(m, row) else {
                    return fill_required(m, row, access);
                };
                self.0.roles.borrow_mut().push(p.clone());
                p
            }
        };
        m.hide_extra();
        m.supply_roles(row, &plan);
        Ok(())
    }

    fn told(&self, i: &Rc<Item>) {
        let object = i.object.borrow().clone();
        if let (Some(at), Some(o)) = (i.index.get(), &object) {
            self.0.listeners.tell(&Event::Made(at, o));
        }
        self.let_go(i, false);
    }

    fn let_go(&self, i: &Rc<Item>, reuse: bool) {
        i.held.set(i.held.get().saturating_sub(1));
        if i.held.get() > 0 {
            return;
        }
        self.take_out(i);
        let Some(o) = i.object.borrow().clone() else { return };
        if reuse && !i.index.get().is_some_and(is_loose) {
            i.pooled.set(0);
            self.0.pool.borrow_mut().push(i.clone());
            self.0.listeners.tell(&Event::Pooled(&o));
        } else {
            self.0.ending.borrow_mut().push(i.clone());
            self.end(&o);
            self.0.ending.borrow_mut().retain(|o| !Rc::ptr_eq(o, i));
        }
    }

    fn end(&self, o: &Obj) {
        self.0.listeners.tell(&Event::Leaving(o));
        (self.0.retire)(o);
    }

    fn take_pooled(&self, from: &Obj, index: usize) -> Option<Rc<Item>> {
        let i = {
            let mut pool = self.0.pool.borrow_mut();
            let fits = |i: &Rc<Item>| i.from == *from;
            let at = pool.iter().position(|i| fits(i) && i.index.get() == Some(index));
            let at = at.or_else(|| pool.iter().position(fits))?;
            pool.remove(at)
        };
        i.held.set(1);
        self.add(&i, index);
        i.set_index(Some(index));
        // No borrow across take_values: a role handler can replace the model.
        if !matches!(&*self.0.rows.borrow(), Rows::Model(_)) {
            i.take_values(&self.row(i.row.engine(), index));
        }
        i.data_changed(&[]);
        let o = i.object.borrow().clone();
        if let Some(o) = &o {
            self.0.listeners.tell(&Event::Reused(index, o));
        }
        Some(i)
    }

    fn cancel_pending(&self, i: &Rc<Item>) {
        let making = i.making.take();
        if let Some(m) = making {
            self.take_out(i);
            m.cancel();
        }
    }

    fn model_changed(&self, c: &Change) {
        // Nothing happens to the rows before. Most lists change at their end, where no item may be yet.
        let from = match *c {
            Change::Insert { at, .. } | Change::Remove { at, .. } | Change::Data { at, .. } => at,
            Change::Move { from, to, .. } => from.min(to),
            Change::Reset => 0,
        };
        let mut all = Vec::new();
        if mark(from) <= self.0.top.get() {
            let items = self.0.items.borrow();
            all.extend(items.iter().filter(|i| i.index.get().is_some_and(|at| at >= from)).cloned());
        }
        all.extend_from_slice(&self.0.ending.borrow());
        all.sort_by_key(|i| i.index.get());
        let outer = self.0.shifting.replace(true);
        // Those that wait to be used again hear nothing.
        for i in &all {
            let Some(at) = i.index.get().filter(|at| !is_loose(*at)) else { continue };
            match c {
                Change::Data { at: from, count, roles } => {
                    if (*from..from + count).contains(&at) {
                        i.data_changed(roles);
                    }
                }
                c => {
                    let next = moved(at, c);
                    // By the time views hear about removal, the old index can
                    // already name a different row. Cancel by identity here,
                    // before a pending delegate can read roles from a dead row.
                    match next {
                        Some(row) => self.reaches(row),
                        None => self.cancel_pending(i),
                    }
                    i.set_index(next);
                }
            }
        }
        self.0.shifting.set(outer);
        if !outer && self.0.added.take() && self.shares_a_row() {
            self.0.shared.set(true);
        }
        if *c == Change::Reset {
            self.0.names.take();
            self.0.roles.borrow_mut().clear();
            self.drain(0);
        }
        if let Change::Data { at, count, roles } = c
            && let Some(d) = self.delegate().filter(is_chooser)
            && (roles.is_empty() || roles.contains(&Atom::new(&chooser::role(&d))))
        {
            return self.replace(*at, *count);
        }
        self.0.listeners.tell(&Event::Rows(std::slice::from_ref(c)));
    }

    /// Destroys what is left, at the end of the view.
    pub fn clear(&self) {
        self.stop_watching();
        self.leave_chooser();
        self.drain(0);
        for i in self.0.items.take() {
            let making = i.making.take();
            if let Some(m) = making {
                m.cancel();
            }
            let o = i.object.borrow().clone();
            if let Some(o) = o {
                self.end(&o);
            }
        }
    }
}

/// Where a row is after a change. `None` when it is gone.
pub fn moved(at: usize, c: &Change) -> Option<usize> {
    match *c {
        Change::Insert { at: from, count } if at >= from => Some(at + count),
        Change::Remove { at: from, count } if at >= from => (at >= from + count).then(|| at - count),
        Change::Move { from, to, count } => Some(if (from..from + count).contains(&at) {
            at - from + to
        } else if at >= from + count && at < to + count {
            at - count
        } else if at >= to && at < from {
            at + count
        } else {
            at
        }),
        Change::Reset => None,
        _ => Some(at),
    }
}

/// Repeated list and grid delegates share a mapping, never values or
/// dependencies. Different chooser branches can share a type yet supply
/// different initial properties, so also check the missing slot sequence.
pub(crate) struct Roles {
    target: Rc<Type>,
    source: Rc<Type>,
    missing: Vec<Slot>,
    copies: Vec<RoleCopy>,
}

impl Roles {
    fn matches(&self, m: &Making, row: &Obj) -> bool {
        Rc::ptr_eq(&self.source, row.ty())
            && Rc::ptr_eq(&self.target, m.root().ty())
            && m.missing_slots().eq(self.missing.iter().copied())
    }

    fn plan(m: &Making, row: &Obj) -> Option<Rc<Self>> {
        m.missing_slots().next()?;
        let missing = m.missing();
        if missing.len() > u64::BITS as usize {
            return None;
        }
        let target = m.root().ty();
        let source = row.ty();
        let mut copies = Vec::with_capacity(missing.len());
        for &slot in &missing {
            let p = &target.props[slot];
            if p.has(flag::ALIAS) {
                return None;
            }
            let from = source.slot(p.name).filter(|s| *s > 0)?;
            // An alias reads its target, which can change without a model
            // signal. Keep a real binding for those and unusual conversions.
            let ty = match p.ty {
                PropTy::Native(t @ (Ty::Var | Ty::Bool | Ty::Int | Ty::Real | Ty::String))
                    if !source.brief(from).has(flag::ALIAS) && !p.has(flag::RESET) && from != row::ROW =>
                {
                    Some(t)
                }
                _ => None,
            };
            copies.push(RoleCopy { slot, from, ty });
        }
        copies.sort_by_key(|c| role_order(c.from));
        Some(Rc::new(Self { target: target.clone(), source: source.clone(), missing, copies }))
    }

    pub(crate) fn install(self: &Rc<Self>, target: &Obj, row: &Obj, batch: &mut Batch) {
        let links = Rc::new(RoleLinks {
            plan: self.clone(),
            target: target.downgrade(),
            row: row.clone(),
            active: Cell::new(0),
            running: Cell::new(0),
        });
        let state = row.state::<Row>().expect("a delegate's row");
        state.links.set(Rc::downgrade(&links)).expect("one delegate per row");
        target.bind_roles(links.clone());
        for (i, c) in self.copies.iter().enumerate() {
            if target.is_ending() {
                break;
            }
            if c.ty.is_none() || row.is_heard(SigId::changed(c.from)) {
                batch.bind_role(target, c.slot, row, c.from);
                continue;
            }
            target.begin_role(c.slot);
            links.active.set(links.active.get() | (1 << i));
            links.copy(target, state, i, true);
        }
    }
}

struct RoleCopy {
    slot: Slot,
    from: Slot,
    ty: Option<Ty>,
}

/// The delegate owns the row. A model notification only borrows its
/// route back to this delegate, even while an item is in the reuse pool.
pub(crate) struct RoleLinks {
    plan: Rc<Roles>,
    target: WeakObj,
    row: Obj,
    active: Cell<u64>,
    running: Cell<u64>,
}

impl RoleLinks {
    fn find(&self, slot: Slot) -> Option<usize> {
        self.plan.copies.iter().position(|c| c.slot == slot).filter(|i| self.active.get() & (1 << i) != 0)
    }

    pub(crate) fn has(&self, slot: Slot) -> bool {
        self.find(slot).is_some()
    }

    pub(crate) fn detach(&self, slot: Slot) {
        if let Some(i) = self.find(slot) {
            self.active.set(self.active.get() & !(1 << i));
        }
    }

    pub(crate) fn saved(&self, target: &Obj, slot: Slot) -> Rc<Binding> {
        let c = &self.plan.copies[self.find(slot).unwrap()];
        Binding::saved_role(target, slot, &self.row, c.from)
    }

    fn update(&self, state: &Row, from: Slot) {
        if let Some(i) = self.plan.copies.iter().position(|c| c.from == from)
            && self.active.get() & (1 << i) != 0
            && let Some(target) = self.target.upgrade().filter(|t| !t.is_silent())
        {
            self.copy(&target, state, i, false);
        }
    }

    fn copy(&self, target: &Obj, state: &Row, i: usize, initial: bool) {
        let c = &self.plan.copies[i];
        let bit = 1 << i;
        if self.running.get() & bit != 0 {
            target.warn(&format!("Binding loop detected for property \"{}\"", target.ty().props[c.slot].name));
            return;
        }
        self.running.set(self.running.get() | bit);
        let v = target.engine().untracked(|| {
            if self.plan.source.brief(c.from).has(flag::COMPUTED) {
                state.read(&self.row, c.from)
            } else {
                self.row.get(c.from)
            }
        });
        if self.active.get() & bit != 0 {
            match (c.ty, &v) {
                (Some(Ty::Var), _)
                | (Some(Ty::Real), Value::Number(_))
                | (Some(Ty::Bool), Value::Bool(_))
                | (Some(Ty::String), Value::String(_)) => target.store_role(c.slot, v),
                (Some(Ty::Int), Value::Number(n)) => {
                    target.store_role(c.slot, Value::from(crate::coerce::to_int32(*n)))
                }
                _ => {
                    if let Err(e) = target.write_bound(c.slot, v) {
                        if initial && self.active.get() & bit != 0 {
                            Binding::failed_role(target, c.slot, &self.row, c.from, e);
                        } else {
                            target.engine().warn(&e);
                        }
                    }
                }
            }
        }
        self.running.set(self.running.get() & !bit);
    }
}

fn role_order(s: Slot) -> usize {
    if s < FIRST_NAME { usize::MAX - 1 } else { s }
}

/// Gives a delegate's required properties what its row has under their names. A delegate that has any gets nothing in
/// another way.
pub(crate) fn fill_required(m: &mut Making, row: &Obj, access: Access) -> Result<(), Error> {
    let missing = m.missing();
    if missing.is_empty() {
        return Ok(());
    }
    m.hide_extra();
    let mut found: smallvec::SmallVec<[(Slot, Option<Slot>, Atom); 8]> = missing
        .into_iter()
        .map(|s| {
            let name = m.root().ty().props[s].name;
            (s, row.ty().slot(name).filter(|n| *n > 0), name)
        })
        .collect();
    // The model's names first, the index last: as Qt fills them in.
    found.sort_by_key(|(_, from, _)| from.map_or(usize::MAX, role_order));
    for (slot, from, name) in found {
        let Some(from) = from else {
            // Fields of a plain object count here, though not as names.
            if let Some(Value::Js(r)) = row.ty().slot(known::MODEL_DATA).map(|s| row.get(s)) {
                let v = row.engine().js().get(&r, name.str());
                if !matches!(v, Value::Undefined) {
                    m.init(slot, v)?;
                }
            }
            continue;
        };
        let row = row.clone();
        if access != Access::Qt5ReadWrite {
            m.init_with(slot, |o| {
                follow(o, slot, &row, from, access);
                Ok(())
            })?;
            continue;
        }
        m.init_with(slot, move |o| {
            Batch::default().bind_role(o, slot, &row, from);
            Ok(())
        })?;
    }
    Ok(())
}

/// Keeps a required property and its row's value the same without a binding, which a write would end.
fn follow(o: &Obj, slot: Slot, row: &Obj, from: Slot, access: Access) {
    o.set(slot, row.read(from));
    let item = o.downgrade();
    row.on(SigId::changed(from), move |row, _| {
        if let Some(o) = item.upgrade().filter(|o| o.binding(slot).is_none()) {
            o.set(slot, row.read(from));
        }
    });
    if access == Access::ReadWrite && from >= FIRST_NAME {
        let row = row.downgrade();
        o.on(SigId::changed(slot), move |o, _| {
            let v = o.get(slot);
            if let Some(row) = row.upgrade().filter(|r| !r.read(from).same(&v)) {
                row.set(from, v);
            }
        });
    }
}

impl Item {
    fn set_index(&self, index: Option<usize>) {
        if self.index.replace(index) == index {
            return;
        }
        let v = index.filter(|i| !is_loose(*i)).map_or(Value::Number(-1.0), Value::from);
        self.row.set_together(&[(row::INDEX, v.clone()), (row::ROW, v)]);
    }

    fn data_changed(&self, roles: &[Atom]) {
        let props = &self.row.ty().props;
        let state = self.row.state::<Row>();
        for (slot, p) in props.iter().enumerate().skip(FIRST_NAME).filter(|(_, p)| p.has(flag::COMPUTED)) {
            if roles.is_empty() || roles.contains(&p.name) || p.name == known::MODEL_DATA {
                if let Some(state) = state {
                    state.update(slot);
                }
                self.row.announce(slot);
            }
        }
    }

    fn take_values(&self, other: &Obj) {
        for slot in FIRST_NAME..self.row.ty().props.len().min(other.ty().props.len()) {
            if !self.row.ty().brief(slot).has(flag::ALIAS) {
                self.row.set(slot, other.get(slot));
            } else if let Some(a) = other.alias(slot) {
                self.row.retarget(slot, a);
            }
        }
        other.destroy();
    }
}

impl Instances for Delegates {
    fn count(&self) -> usize {
        if self.0.delegate.borrow().is_none() { 0 } else { self.0.rows.borrow().count() }
    }

    fn object(&self, index: usize, mode: Mode) -> Option<Obj> {
        if index >= self.count() && !(is_loose(index) && self.0.delegate.borrow().is_some()) {
            return None;
        }
        let known = self.item_at(index);
        let item = match known {
            Some(i) => {
                i.held.set(i.held.get() + 1);
                i
            }
            // Held for the caller from the start: those told of it may let go of theirs.
            None => self.make(index, mode)?,
        };
        if mode == Mode::Now {
            let making = item.making.borrow().clone();
            if let Some(m) = making {
                m.force();
            }
        }
        let o = item.object.borrow().clone().filter(|o| !o.is_destroyed());
        if o.is_none() {
            item.held.set(item.held.get().saturating_sub(1));
        }
        o
    }

    fn release(&self, o: &Obj, reuse: bool) {
        if let Some(i) = self.item_of(o) {
            self.let_go(&i, reuse);
        }
    }

    fn cancel(&self, index: usize) {
        let Some(i) = self.item_at(index) else { return };
        self.cancel_pending(&i);
    }

    fn index_of(&self, o: &Obj) -> Option<usize> {
        self.item_of(o)?.index.get()
    }

    fn value(&self, index: usize, role: &str) -> Value {
        if let Some(l) = self.0.loose.borrow().get(&index) {
            return l.borrow().get(&Atom::new(role)).cloned().unwrap_or_default();
        }
        let rows = self.0.rows.borrow().clone();
        match &rows {
            Rows::Count(n) => {
                if index < *n {
                    Value::from(index)
                } else {
                    Value::Undefined
                }
            }
            Rows::Values(v) => match v.get(index) {
                Some(Value::Js(r)) if role != "modelData" => {
                    self.0.owner.upgrade().map_or(Value::Undefined, |o| o.engine().js().get(r, role))
                }
                v => v.cloned().unwrap_or_default(),
            },
            Rows::Objects(v) => match v.get(index) {
                Some(o) if role != "modelData" => o.get_named(role).unwrap_or_default(),
                o => Value::object(o.cloned()),
            },
            Rows::Model(m) => m.as_model().map_or(Value::Undefined, |m| m.data(index, Atom::new(role))),
        }
    }

    fn drain(&self, turns: u32) {
        let old: Vec<_> = {
            let mut pool = self.0.pool.borrow_mut();
            pool.iter().for_each(|i| i.pooled.set(i.pooled.get() + 1));
            let (old, left) = pool.drain(..).partition(|i| i.pooled.get() > turns);
            *pool = left;
            old
        };
        for i in old {
            let o = i.object.borrow().clone();
            if let Some(o) = o {
                self.end(&o);
            }
        }
    }

    fn watch(&self, l: &Listener) {
        self.0.listeners.add(l);
    }
}
