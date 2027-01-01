//! `ListModel` and `ListElement`.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use super::item_model::{self, ITEM_MODEL, int};
use crate::atom::{Atom, known};
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::create::CustomValue;
use crate::engine::Engine;
use crate::error::Error;
use crate::model::{Change, Model, Watcher, Watchers};
use crate::object::{Obj, WeakObj};
use crate::types::{Def, Native, PropInfo, PropTy, Slot, Ty, Type, flag};
use crate::value::Value;

type R = Result<Value, Error>;

class! {
    pub LIST_MODEL "ListModel": ITEM_MODEL, mod list_model {
        state: |o| Rc::new(ListState { me: o.downgrade(), ..Default::default() });
        default: "";
        custom: true;
        props {
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            DYNAMIC "dynamicRoles": Ty::Bool;
        }
        methods {
            "clear()" => |o, _| { remove(o, 0..len(o) as usize); Ok(Value::Undefined) };
            "remove" => |o, a| {
                if !(1..=2).contains(&a.len()) {
                    o.warn("remove: incorrect number of arguments");
                    return Ok(Value::Undefined);
                }
                let (at, n, len) = (int(a, 0), if a.len() > 1 { int(a, 1) } else { 1 }, len(o));
                if at < 0 || n <= 0 || at + n > len {
                    o.warn(&format!("remove: indices [{at} - {}] out of range [0 - {len}]", at + n));
                } else {
                    remove(o, at as usize..(at + n) as usize);
                }
                Ok(Value::Undefined)
            };
            "append" => |o, a| {
                let at = state(o).rows.borrow().len();
                insert(o, at, a.first(), "append")
            };
            "insert" => |o, a| {
                let at = int(a, 0);
                if a.len() < 2 {
                    o.warn("insert: value is not an object");
                } else if at < 0 || at > len(o) {
                    o.warn(&format!("insert: index {at} out of range"));
                } else {
                    insert(o, at as usize, a.get(1), "insert")?;
                }
                Ok(Value::Undefined)
            };
            "get(int)" => |o, a| {
                let at = int(a, 0);
                Ok(if at < 0 || at >= len(o) { Value::Undefined } else { Value::Object(row_object(o, at as usize)) })
            };
            "set(int,QJSValue)" => |o, a| {
                let (at, len) = (int(a, 0), len(o));
                if at == len {
                    return insert(o, at as usize, a.get(1), "set");
                }
                let Some(fields) = a.get(1).and_then(|v| Fields::of(o.engine(), v)) else {
                    o.warn("set: value is not an object");
                    return Ok(Value::Undefined);
                };
                if at < 0 || at > len {
                    o.warn(&format!("set: index {at} out of range"));
                } else {
                    set(o, at as usize, fields.0, How::Set, true);
                }
                Ok(Value::Undefined)
            };
            "setProperty(int,QString,QVariant)" => |o, a| {
                let at = int(a, 0);
                if at < 0 || at >= len(o) {
                    o.warn(&format!("set: index {at} out of range"));
                } else if let (Some(name), Some(v)) = (a.get(1), a.get(2)) {
                    set(o, at as usize, vec![(Atom::new(&name.text()), v.clone())], How::SetProperty, true);
                }
                Ok(Value::Undefined)
            };
            "move(int,int,int)" => |o, a| {
                let (from, to, n, len) = (int(a, 0), int(a, 1), int(a, 2), len(o));
                if n == 0 || from == to {
                    return Ok(Value::Undefined);
                }
                if from < 0 || to < 0 || n < 0 || from + n > len || to + n > len {
                    o.warn("move: out of range");
                } else {
                    move_rows(o, from as usize, to as usize, n as usize);
                }
                Ok(Value::Undefined)
            };
            "sync()" => |o, _| {
                if crate::worker::sync(o) {
                    return Ok(Value::Undefined);
                }
                o.warn("List sync() can only be called from a WorkerScript");
                Ok(Value::Undefined)
            };
        }
    }
}

class! {
    pub LIST_ELEMENT "ListElement": QT_OBJECT, mod list_element {
        state: |_| Rc::new(ElementState::default());
        default: "";
        custom: true;
    }
}

class! {
    /// What `get` gives: the row's roles as properties of a type derived from this one.
    pub LIST_ROW "QObject", mod list_row {
        kind: Kind::Abstract("");
        state: |_| Rc::new(RowState::default());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    String,
    Number,
    Bool,
    List,
    QObject,
    VariantMap,
    DateTime,
    Url,
    Function,
}

/// Rows of values under named roles. A role keeps the type of the first value it got.
#[derive(Default)]
pub struct ListState {
    me: WeakObj,
    pub(super) dynamic: Cell<bool>,
    has_declarations: Cell<bool>,
    pub(super) roles: RefCell<Vec<(Atom, Kind)>>,
    pub(super) rows: RefCell<Vec<Rc<Row>>>,
    watchers: Watchers,
    /// How often the rows changed.
    pub(super) edits: Cell<u64>,
    /// Of the objects `get` gives, made for the roles there were then.
    row_type: RefCell<Option<Rc<Type>>>,
}

#[derive(Default)]
pub(super) struct Row {
    /// The same in a worker's copy of the model. 0 until there is one.
    pub(super) id: Cell<u64>,
    pub(super) values: RefCell<Vec<Value>>,
    object: RefCell<WeakObj>,
}

impl Row {
    pub(super) fn value(&self, role: usize) -> Value {
        self.values.borrow().get(role).cloned().unwrap_or_default()
    }
}

pub(super) fn state(o: &Obj) -> &ListState {
    o.state().expect("a ListModel has its state")
}

fn len(o: &Obj) -> i64 {
    state(o).rows.borrow().len() as i64
}

/// A value and the kind of role it goes in.
fn keep(o: &Obj, v: Value) -> (Value, Kind) {
    let js = o.engine().js();
    let list = |items: Vec<Value>| {
        let m = Obj::of(o.engine(), &LIST_MODEL);
        m.set_parent(Some(o));
        let s = state(&m);
        s.dynamic.set(state(o).dynamic.get());
        m.set_quiet(list_model::DYNAMIC, s.dynamic.get());
        for i in items {
            let fields = Fields::of(o.engine(), &i).map(|f| f.0);
            // With dynamic roles anything is a row, even without a role.
            if let Some(f) = fields.or_else(|| s.dynamic.get().then(Vec::new)) {
                let row = Rc::default();
                fill(&m, &row, f, How::Inserted);
                s.rows.borrow_mut().push(row);
            }
        }
        (Value::Object(m), Kind::List)
    };
    match v {
        Value::String(_) => (v, Kind::String),
        Value::Number(_) => (v, Kind::Number),
        Value::Bool(_) => (v, Kind::Bool),
        Value::Url(_) => (v, Kind::Url),
        Value::Date(_) => (v, Kind::DateTime),
        Value::Object(_) => (v, Kind::QObject),
        Value::Array(a) => list(a.to_vec()),
        Value::List(l) => list(l.to_vec().into_iter().map(Value::Object).collect()),
        Value::Js(ref r) => {
            if js.is_function(&v) {
                return (v, Kind::Function);
            }
            if let Some(Value::Array(a)) = js.unpack(r, Ty::Array) {
                return list(a.to_vec());
            }
            if let Some(ms) = js.date(r) {
                return (Value::Date(ms), Kind::DateTime);
            }
            if js.is_plain(r) { (js.as_map(&v), Kind::VariantMap) } else { (Value::Undefined, Kind::VariantMap) }
        }
        v => (js.as_map(&v), Kind::VariantMap),
    }
}

/// What a role gives for a row that never got a value.
fn unset(k: Kind) -> Value {
    match k {
        Kind::String => Value::str(""),
        Kind::Number => Value::Number(0.0),
        Kind::Bool => Value::Bool(false),
        Kind::QObject => Value::Null,
        _ => Value::Undefined,
    }
}

/// The fields of an object given for a row.
struct Fields(Vec<(Atom, Value)>);

impl Fields {
    fn of(e: &Engine, v: &Value) -> Option<Self> {
        match v {
            Value::Js(r) if !e.js().is_function(v) => Some(Self(e.js().entries_with(r, Atom::new))),
            // A row of a model, or any object.
            Value::Object(o) => {
                let is_row = o.is_class(&LIST_ROW);
                let is_role = |s, name| if is_row { s >= LIST_ROW.slot_count() } else { name != known::OBJECT_NAME };
                let props = o.ty().props.iter().enumerate().filter(|(s, p)| is_role(*s, p.name));
                Some(Self(props.map(|(s, p)| (p.name, o.get(s))).collect()))
            }
            _ => None,
        }
    }
}

fn array_items(e: &Engine, v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::Array(a) => Some(a.to_vec()),
        Value::Js(r) if e.js().is_array(r) => match e.js().unpack(r, Ty::Array)? {
            Value::Array(a) => Some(a.to_vec()),
            _ => None,
        },
        _ => None,
    }
}

/// Fill without collecting a change list for a newly inserted row.
fn fill(o: &Obj, row: &Row, fields: Vec<(Atom, Value)>, how: How) {
    fill_row(o, row, fields, how, |_| {});
}

/// What brings a value to a role. Each treats those that don't fit in its own way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Declared,
    Inserted,
    Set,
    SetProperty,
    /// A role written as a property.
    Written,
}

fn fill_row(o: &Obj, row: &Row, fields: Vec<(Atom, Value)>, how: How, mut changed: impl FnMut(Atom)) {
    let s = state(o);
    let fixed = !s.dynamic.get();
    for (name, v) in fields {
        let known = s.roles.borrow().iter().position(|(n, _)| *n == name);
        if fixed && how == How::SetProperty && !can_be_property(o.engine(), &v) {
            o.engine().warn(&unplaced("Can't create role for unsupported data type".into()));
            continue;
        }
        if v.is_nullish() && fixed {
            let Some(at) = known.filter(|_| how != How::Inserted) else {
                if how == How::Set {
                    continue;
                }
                let what = if matches!(v, Value::Null) { "a null" } else { "a undefined" };
                o.engine().warn(&unplaced(format!(
                    "{name} is {v}. Adding an object with {what} member does not create a role for it."
                )));
                continue;
            };
            if let Some(held) = row.values.borrow_mut().get_mut(at) {
                let dated = s.roles.borrow()[at].1 == Kind::DateTime;
                *held = if dated { Value::Date(f64::NAN) } else { Value::Undefined };
            }
            changed(name);
            continue;
        }
        let (mut v, mut kind) = if v.is_nullish() { (v, Kind::VariantMap) } else { keep(o, v) };
        if fixed && how == How::Inserted && kind == Kind::Function {
            (v, kind) = (Value::Undefined, Kind::VariantMap)
        }
        let map = (how == How::SetProperty && kind == Kind::VariantMap).then(|| std::mem::take(&mut v));
        if fixed && how == How::SetProperty && (map.is_some() || kind == Kind::List) {
            (v, kind) = (Value::Undefined, Kind::List)
        }
        let at = known.unwrap_or_else(|| place_of(s, name, kind));
        let want = s.roles.borrow()[at].1;
        if want != kind && fixed {
            // Written to, only a list is told of, and the other way round.
            if how != How::Written || kind == Kind::List {
                let (from, to) = if how == How::Written { (want, kind) } else { (kind, want) };
                o.engine().warn(&unplaced(format!(
                    "Can't assign to existing role '{name}' of different type [{from:?} -> {to:?}]"
                )));
            }
            if how != How::SetProperty || want == Kind::QObject {
                continue;
            }
            v = match map {
                Some(map) if want == Kind::VariantMap => map,
                _ => converted(&v, want),
            };
        }
        let old = {
            let mut values = row.values.borrow_mut();
            if values.len() <= at {
                values.resize(at + 1, Value::Undefined);
            }
            if !values[at].same(&v) {
                changed(name);
            }
            std::mem::replace(&mut values[at], v)
        };
        if want == Kind::List
            && let Value::Object(m) = &old
            && m.parent().as_ref() == Some(o)
        {
            m.destroy_later();
        }
    }
}

/// Whether `setProperty` takes a value. It refuses objects of the engine and those that stand for a value.
fn can_be_property(e: &Engine, v: &Value) -> bool {
    match v {
        Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Url(_)
        | Value::Date(_)
        | Value::Array(_)
        | Value::List(_) => true,
        Value::Js(r) => e.js().is_function(v) || e.js().is_array(r) || e.js().date(r).is_some() || e.js().is_plain(r),
        _ => false,
    }
}

/// What `setProperty` makes of a value for a role of another kind.
fn converted(v: &Value, want: Kind) -> Value {
    match (want, v) {
        (Kind::Number, Value::String(_) | Value::Bool(_)) => {
            Some(v.number()).filter(|n| !n.is_nan()).unwrap_or(0.).into()
        }
        (Kind::String, Value::Date(ms)) => {
            Value::str(crate::civil::iso(*ms).map_or_else(String::new, |(text, _)| text))
        }
        (Kind::String, Value::Number(n)) if n.is_nan() => Value::str("nan"),
        (Kind::String, Value::Number(_) | Value::Bool(_) | Value::Url(_)) => Value::String(v.text()),
        (Kind::Bool, Value::String(s)) => Value::Bool(!matches!(&*s.to_lowercase(), "" | "0" | "false")),
        (Kind::Bool, Value::Number(n)) => Value::Bool(*n != 0. && !n.is_nan()),
        (Kind::Url, Value::String(s)) => Value::Url(s.clone()),
        (Kind::DateTime, _) => Value::Date(f64::NAN),
        _ => Value::Undefined,
    }
}

/// The place of a role, which is made when there is none.
pub(super) fn place_of(s: &ListState, name: Atom, kind: Kind) -> usize {
    let known = s.roles.borrow().iter().position(|(n, _)| *n == name);
    known.unwrap_or_else(|| {
        s.roles.borrow_mut().push((name, kind));
        s.row_type.take();
        s.roles.borrow().len() - 1
    })
}

/// Some of Qt's messages come without a place.
fn unplaced(m: String) -> Error {
    Error::new(format!("<Unknown File>: {m}"))
}

fn insert(o: &Obj, at: usize, v: Option<&Value>, what: &str) -> R {
    let e = o.engine();
    let v = v.cloned().unwrap_or_default();
    let many = array_items(e, &v);
    let is_one = many.is_none();
    let items = many.unwrap_or_else(|| vec![v]);
    let mut rows = Vec::with_capacity(items.len());
    for i in &items {
        let f = match Fields::of(e, i) {
            Some(f) => f,
            None if is_one => {
                o.warn(&format!("{what}: value is not an object"));
                return Ok(Value::Undefined);
            }
            // In an array it is a row without values.
            None => Fields(Vec::new()),
        };
        let row = Rc::new(Row::default());
        row.values.borrow_mut().reserve_exact(f.0.len());
        fill(o, &row, f.0, How::Inserted);
        rows.push(row);
    }
    let count = rows.len();
    if count > 0 {
        item_model::before(o, &Change::Insert { at, count });
        // Whoever heard of it may have changed the model.
        let at = at.min(state(o).rows.borrow().len());
        state(o).rows.borrow_mut().splice(at..at, rows);
        tell(o, &Change::Insert { at, count });
        o.announce(list_model::COUNT);
    }
    Ok(Value::Undefined)
}

fn remove(o: &Obj, range: Range<usize>) {
    if range.is_empty() {
        return;
    }
    let gone = take_rows(o, range);
    o.announce(list_model::COUNT);
    drop_rows(o, gone);
}

/// Without telling of the new count.
pub(super) fn remove_rows(o: &Obj, range: Range<usize>) {
    let gone = take_rows(o, range);
    drop_rows(o, gone);
}

fn take_rows(o: &Obj, range: Range<usize>) -> Vec<Rc<Row>> {
    let (at, count) = (range.start, range.len());
    let c = Change::Remove { at, count };
    item_model::before(o, &c);
    let gone = {
        let mut rows = state(o).rows.borrow_mut();
        let end = range.end.min(rows.len());
        rows.drain(range.start.min(end)..end).collect()
    };
    tell(o, &c);
    gone
}

fn drop_rows(o: &Obj, gone: Vec<Rc<Row>>) {
    let mut ends = Vec::new();
    for row in gone {
        ends.extend(row.object.borrow().upgrade());
        for v in row.values.take() {
            if let Value::Object(m) = v
                && m.is_class(&LIST_MODEL)
                && m.parent().as_ref() == Some(o)
            {
                ends.push(m);
            }
        }
    }
    if !ends.is_empty() {
        let model = o.clone();
        o.engine().later(move || model.destroy_all(&ends));
    }
}

fn move_rows(o: &Obj, from: usize, to: usize, count: usize) {
    let c = Change::Move { from, to, count };
    item_model::before(o, &c);
    {
        let mut rows = state(o).rows.borrow_mut();
        if from.max(to) + count > rows.len() {
            return;
        }
        let taken: Vec<_> = rows.drain(from..from + count).collect();
        rows.splice(to..to, taken);
    }
    tell(o, &c);
}

fn set(o: &Obj, at: usize, fields: Vec<(Atom, Value)>, how: How, tell_row: bool) {
    let Some(row) = state(o).rows.borrow().get(at).cloned() else { return };
    let mut roles = Vec::new();
    fill_row(o, &row, fields, how, |name| roles.push(name));
    if !roles.is_empty() {
        row_changed(o, at, &row, roles, tell_row);
    }
}

pub(super) fn row_changed(o: &Obj, at: usize, row: &Row, roles: Vec<Atom>, tell_row: bool) {
    let object = row.object.borrow().upgrade();
    if tell_row && let Some(r) = object {
        roles.iter().filter_map(|n| r.ty().slot(*n)).for_each(|s| r.announce(s));
    }
    tell(o, &Change::Data { at, count: 1, roles });
}

/// First whoever connected to the model itself, then its views.
pub(super) fn tell(o: &Obj, c: &Change) {
    state(o).edits.set(state(o).edits.get() + 1);
    item_model::after(o, c);
    state(o).watchers.tell(c);
}

fn row_object(o: &Obj, at: usize) -> Obj {
    let s = state(o);
    let row = s.rows.borrow()[at].clone();
    if let Some(r) = row.object.borrow().upgrade() {
        return r;
    }
    let mut known = s.row_type.borrow_mut();
    let ty = known.get_or_insert_with(|| {
        let base = o.engine().native_type(&LIST_ROW);
        let mut t = Type::derived(base.name, Some(base.clone()), &LIST_ROW);
        for (name, _) in s.roles.borrow().iter() {
            let ty = PropTy::Native(Ty::Var);
            t.add_prop(PropInfo { name: *name, ty, default: &Def::Zero, flags: flag::COMPUTED });
        }
        Rc::new(t)
    });
    let ty = ty.clone();
    drop(known);
    let r = Obj::new(o.engine(), ty, None);
    r.set_parent(Some(o));
    if let Some(rs) = r.state::<RowState>() {
        *rs.model.borrow_mut() = o.downgrade();
        *rs.row.borrow_mut() = Rc::downgrade(&row);
    }
    r.mark_complete();
    *row.object.borrow_mut() = r.downgrade();
    r
}

impl ListState {
    fn read(&self, row: &Row, role: usize) -> Value {
        match row.value(role) {
            Value::Undefined if !self.dynamic.get() => {
                self.roles.borrow().get(role).map_or(Value::Undefined, |(_, k)| unset(*k))
            }
            v => v,
        }
    }
}

impl Model for ListState {
    fn count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn roles(&self) -> Vec<Atom> {
        self.roles.borrow().iter().map(|(n, _)| *n).collect()
    }

    fn delegate_data(&self, row: usize, position: usize, role: Atom) -> Value {
        if self.roles.borrow().get(position).is_some_and(|(n, _)| *n == role) {
            return self.rows.borrow().get(row).map_or(Value::Undefined, |r| self.read(r, position));
        }
        self.data(row, role)
    }

    fn data(&self, row: usize, role: Atom) -> Value {
        let Some(row) = self.rows.borrow().get(row).cloned() else { return Value::Undefined };
        let at = self.roles.borrow().iter().position(|(n, _)| *n == role);
        // A single role is also `modelData`.
        let only = role == known::MODEL_DATA && self.roles.borrow().len() == 1;
        at.or(only.then_some(0)).map_or(Value::Undefined, |i| self.read(&row, i))
    }

    fn set_data(&self, row: usize, role: Atom, value: Value) -> bool {
        let Some(o) = self.me.upgrade() else { return false };
        let roles = self.roles();
        let role = if role == known::MODEL_DATA && roles.len() == 1 { roles[0] } else { role };
        set(&o, row, vec![(role, value)], How::SetProperty, true);
        true
    }

    fn set_cell(&self, row: usize, _: usize, role: usize, value: Value) -> bool {
        let (Some(o), Some(name)) = (self.me.upgrade(), self.roles().get(role).copied()) else { return false };
        let Some(r) = self.rows.borrow().get(row).cloned() else { return false };
        fill(&o, &r, vec![(name, value)], How::SetProperty);
        // Told of even when the value was the same, or refused.
        row_changed(&o, row, &r, vec![name], true);
        true
    }

    fn watch(&self, w: &Watcher) {
        self.watchers.add(w);
    }
}

const NO_ROLES: &str = "All ListElement declarations are empty, no roles can be created unless dynamicRoles is set.";

impl Native for ListState {
    fn read(&self, _: &Obj, slot: Slot) -> Value {
        if slot == list_model::COUNT { Value::from(self.count()) } else { Value::Undefined }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == list_model::DYNAMIC {
            let on = value.truthy();
            if on && !self.roles.borrow().is_empty() {
                o.warn("unable to enable dynamic roles as this model is not empty");
                return None;
            }
            if !on && self.dynamic.get() && !self.roles.borrow().is_empty() {
                o.warn("unable to enable static roles as this model is not empty");
                return None;
            }
            if on && !self.rows.take().is_empty() {
                o.warn(NO_ROLES);
            }
            self.dynamic.set(on);
        }
        Some(value)
    }

    fn complete(&self, o: &Obj) {
        // A binding can append empty tracker rows before completion. Only
        // declarative ListElements need a statically discoverable role.
        if self.has_declarations.get() && self.roles.borrow().is_empty() && self.count() > 0 {
            o.warn(NO_ROLES);
        }
    }

    fn custom(&self, o: &Obj, name: Atom, value: CustomValue) {
        let element = match value {
            CustomValue::Object(e) if name.str().is_empty() => e,
            // The linker refuses any other.
            _ => return,
        };
        if let Some(fields) = element_fields(&element) {
            self.has_declarations.set(true);
            let row = Rc::new(Row::default());
            fill(o, &row, fields, How::Declared);
            self.rows.borrow_mut().push(row);
        }
        element.destroy();
    }

    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}

// Elements

#[derive(Default)]
struct ElementState {
    fields: RefCell<Vec<(Atom, Value)>>,
    /// Those given in a list.
    nested: RefCell<Vec<(Atom, Vec<Obj>)>>,
}

impl Native for ElementState {
    fn custom(&self, o: &Obj, name: Atom, value: CustomValue) {
        let v = match value {
            CustomValue::Value(Value::Null) => {
                return o.engine().warn(&unplaced("Can't create role for unsupported data type".into()));
            }
            CustomValue::Value(v) => v,
            CustomValue::Script { scope, func } => match scope.eval(func) {
                Ok(v) => v,
                Err(e) => return o.engine().warn(&scope.place(e, func)),
            },
            CustomValue::Object(e) => {
                let mut nested = self.nested.borrow_mut();
                match nested.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, all)) => all.push(e),
                    None => {
                        nested.push((name, vec![e]));
                        self.fields.borrow_mut().push((name, Value::Undefined));
                    }
                }
                return;
            }
        };
        self.fields.borrow_mut().push((name, v));
    }
}

/// The values of a `ListElement`, with lists of elements as arrays of objects.
fn element_fields(e: &Obj) -> Option<Vec<(Atom, Value)>> {
    let s = e.state::<ElementState>()?;
    let mut fields = s.fields.take();
    for (name, all) in s.nested.take() {
        let rows = all.iter().filter_map(element_fields).map(|f| {
            let names: Vec<_> = f.iter().map(|(n, _)| n.str()).collect();
            let f: Vec<_> = names.iter().zip(&f).map(|(n, (_, v))| (&**n, v.clone())).collect();
            e.engine().js().object(&f)
        });
        let rows = Value::from(rows.collect::<Vec<_>>());
        if let Some((_, v)) = fields.iter_mut().find(|(n, _)| *n == name) {
            *v = rows;
        }
    }
    Some(fields)
}

// What `get` gives

/// Writes a role that the object's type doesn't have. Like Qt, says nothing when the model has none of that name.
pub(crate) fn set_role(row: &Obj, name: Atom, value: Value) {
    let Some(s) = row.state::<RowState>() else { return };
    let (Some(m), Some(r)) = (s.model.borrow().upgrade(), s.row.borrow().upgrade()) else { return };
    let at = state(&m).rows.borrow().iter().position(|x| Rc::ptr_eq(x, &r));
    if let Some(at) = at.filter(|_| state(&m).roles().contains(&name)) {
        set(&m, at, vec![(name, value)], How::Written, false);
    }
}

#[derive(Default)]
struct RowState {
    model: RefCell<WeakObj>,
    row: RefCell<std::rc::Weak<Row>>,
}

impl Native for RowState {
    /// A role that came after the object.
    fn lookup(&self, _: &Obj, name: Atom) -> Option<Value> {
        let (m, row) = (self.model.borrow().upgrade()?, self.row.borrow().upgrade()?);
        let role = state(&m).roles.borrow().iter().position(|(n, _)| *n == name)?;
        Some(state(&m).read(&row, role))
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        let (Some(m), Some(row)) = (self.model.borrow().upgrade(), self.row.borrow().upgrade()) else {
            return Value::Undefined;
        };
        state(&m).read(&row, slot - LIST_ROW.slot_count())
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot < LIST_ROW.slot_count() {
            return None;
        }
        let m = self.model.borrow().upgrade()?;
        let row = self.row.borrow().upgrade()?;
        let at = state(&m).rows.borrow().iter().position(|r| Rc::ptr_eq(r, &row))?;
        set(&m, at, vec![(o.ty().props[slot].name, value)], How::Written, false);
        None
    }
}
