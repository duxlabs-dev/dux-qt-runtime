//! The filters of a `SortFilterProxyModel`.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use crate::atom::Atom;
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::js::JsRef;
use crate::model::Model;
use crate::object::{Obj, WeakObj};
use crate::types::{Member, MethodInfo, Native, SigId, Slot};
use crate::value::Value;

class! {
    pub FILTER "FilterBase": QT_OBJECT, mod filter {
        qt: "QQmlFilterBase";
        kind: Kind::Abstract("");
        state: |_| Rc::new(Filter::default());
        props {
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            INVERTED "inverted": Ty::Bool, flag::FINAL;
            COLUMN "column": Ty::Int, flag::FINAL | flag::COMPUTED;
        }
        signals {
            INVALIDATE_MODEL "invalidateModel";
            INVALIDATE_CACHE "invalidateCache"("filter");
        }
        methods {
            "invalidate()(bool)" => |o, a| {
                if a.first().is_some_and(Value::truthy) {
                    o.emit(filter::INVALIDATE_CACHE, &[Value::Object(o.clone())]);
                }
                o.emit(filter::INVALIDATE_MODEL, &[]);
                Ok(Value::Undefined)
            };
        }
    }
}

class! {
    ROLE_FILTER "RoleFilter": FILTER, mod role {
        kind: Kind::Abstract("");
        props { NAME "roleName": Ty::String => Def::Str("display"); }
    }
}

class! { VALUE_FILTER "ValueFilter": ROLE_FILTER, mod value { props { VALUE "value": Ty::Var; } } }

class! {
    RANGE_FILTER "RangeFilter": ROLE_FILTER, mod range {
        props {
            MINIMUM "minimum": Ty::Var;
            MAXIMUM "maximum": Ty::Var;
        }
        methods {
            "exclusive(QVariant)" => |o, a| {
                let b = Obj::of(o.engine(), &BOUNDARY);
                b.set_script_owned(true);
                b.set_quiet(boundary::VALUE, plain(o, a.first().cloned().unwrap_or_default()));
                Ok(Value::Object(b))
            };
        }
    }
}

class! {
    /// A limit that is outside the range itself.
    BOUNDARY "QQmlRangeFilter::RangeExclusiveBoundary", mod boundary {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Boundary);
        props { VALUE "value": Ty::Var, flag::READONLY; }
    }
}

struct Boundary;

impl Native for Boundary {
    fn printed(&self, o: &Obj) -> Option<String> {
        limit(o).map(|v| v.to_string())
    }
}

class! {
    REG_EXP_FILTER "RegExpFilter": ROLE_FILTER, mod reg_exp {
        state: |_| Rc::new(Pattern::default());
        props { REG_EXP "regExp": Ty::Var, flag::COMPUTED; }
    }
}

class! { FUNCTION_FILTER "FunctionFilter": FILTER, mod function {} }

class! {
    COMPOSITE "CompositeFilterBase": FILTER, mod composite {
        kind: Kind::Abstract("");
        default: "filters";
        props { FILTERS "filters": Ty::List("FilterBase"); }
    }
}

class! { ALL_OF "AllOfFilter": COMPOSITE, mod all_of {} }
class! { ANY_OF "AnyOfFilter": COMPOSITE, mod any_of {} }

pub(super) const TYPES: &[(&str, &crate::types::Class)] = &[
    ("FilterBase", &FILTER),
    ("RoleFilter", &ROLE_FILTER),
    ("ValueFilter", &VALUE_FILTER),
    ("RangeFilter", &RANGE_FILTER),
    ("RegExpFilter", &REG_EXP_FILTER),
    ("FunctionFilter", &FUNCTION_FILTER),
    ("CompositeFilterBase", &COMPOSITE),
    ("AllOfFilter", &ALL_OF),
    ("AnyOfFilter", &ANY_OF),
];

/// Remembers which missing role of which model a filter or sorter told of.
#[derive(Default)]
pub(super) struct Told(RefCell<Option<(WeakObj, Atom)>>);

impl Told {
    pub fn forget(&self) {
        self.0.take();
    }

    /// Whether this is news.
    pub fn note(&self, model: &Obj, name: Atom) -> bool {
        let mut told = self.0.borrow_mut();
        if told.as_ref().is_some_and(|(m, n)| m.is(model) && *n == name) {
            return false;
        }
        *told = Some((model.downgrade(), name));
        true
    }

    /// The number of a role that a filter or sorter names.
    pub fn role(&self, s: &Source, name: Atom) -> Option<usize> {
        let role = s.role(name);
        if role.is_none() && self.note(s.object, name) {
            let e = s.object.engine();
            e.warn(&crate::Error::new(format!("Provided role name {name} doesn't exist in the model")));
        }
        role
    }
}

/// The model behind a proxy, for one pass over its rows.
pub(super) struct Source<'a> {
    pub object: &'a Obj,
    pub model: &'a dyn Model,
    pub columns: usize,
    roles: RefCell<Vec<(Atom, Option<usize>)>>,
}

impl<'a> Source<'a> {
    pub fn of(object: &'a Obj) -> Option<Self> {
        let model = object.as_model()?;
        Some(Self { object, model, columns: model.columns(), roles: RefCell::default() })
    }

    pub fn role(&self, name: Atom) -> Option<usize> {
        if let Some((_, role)) = self.roles.borrow().iter().find(|(n, _)| *n == name) {
            return *role;
        }
        let role = self.model.role(name);
        self.roles.borrow_mut().push((name, role));
        role
    }

    pub fn cell(&self, row: usize, column: usize, role: Option<usize>) -> Value {
        match role {
            Some(role) => self.model.cell(row, column, role),
            None => Value::Undefined,
        }
    }
}

/// How two values compare as Qt's variants: numbers and dates as such, all others by their text.
pub(super) fn compare(a: &Value, b: &Value) -> Ordering {
    let number = |v: &Value| matches!(v, Value::Number(_) | Value::Bool(_)).then(|| v.number());
    if let (Some(x), Some(y)) = (number(a), number(b)) {
        return x.partial_cmp(&y).unwrap_or(Ordering::Equal);
    }
    match (a, b) {
        (Value::Date(x), Value::Date(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        _ if a.same(b) => Ordering::Equal,
        _ => text(a).encode_utf16().cmp(text(b).encode_utf16()),
    }
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, _) | (_, Value::Null) => a.same(b),
        // These have no text to go by.
        (Value::Object(_) | Value::Js(_) | Value::Array(_) | Value::List(_), _)
        | (_, Value::Object(_) | Value::Js(_) | Value::Array(_) | Value::List(_)) => a.same(b),
        _ => compare(a, b) == Ordering::Equal,
    }
}

/// Dates as such, which `var` keeps as JavaScript has them.
fn plain(o: &Obj, v: Value) -> Value {
    if let Value::Js(r) = &v
        && let Some(ms) = o.engine().js().date(r)
    {
        return Value::Date(ms);
    }
    v
}

/// `QVariant::toString`.
pub(super) fn text(v: &Value) -> Rc<str> {
    match v {
        Value::Undefined | Value::Null | Value::Object(_) | Value::Js(_) | Value::Array(_) | Value::List(_) => {
            Rc::from("")
        }
        Value::Date(ms) => {
            use crate::strings::{Format, Locale};
            Rc::from(crate::civil::format(&Locale::new("C"), 2, *ms, Format::Pattern("yyyy-MM-ddTHH:mm:ss.zzz")))
        }
        v => v.text(),
    }
}

#[derive(Default)]
struct Filter {
    /// The column, where one was set.
    column: Cell<Option<i32>>,
    told: Told,
    links: Links,
}

/// The connections of an owner to the objects in one of its lists.
#[derive(Default)]
pub(super) struct Links(RefCell<Vec<(WeakObj, u64)>>);

impl Links {
    /// Listens to `signal` of these objects instead of those before.
    pub fn renew(&self, objects: &[Obj], signal: SigId, f: impl Fn(&Obj) + Clone + 'static) {
        for (o, id) in self.0.take() {
            o.disconnect(id);
        }
        let link = |o: &Obj| {
            let f = f.clone();
            (o.downgrade(), o.on(signal, move |o, _| f(o)))
        };
        *self.0.borrow_mut() = objects.iter().map(link).collect();
    }
}

/// The filter is one of another proxy, or again of this one.
pub(super) fn attached(f: &Obj) {
    if let Some(s) = f.state::<Filter>() {
        s.told.forget();
    }
    if f.is_class(&COMPOSITE) {
        f.objects(composite::FILTERS).iter().for_each(attached);
    }
}

impl Native for Filter {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot != filter::COLUMN {
            return Value::Undefined;
        }
        if o.is_class(&COMPOSITE) {
            o.warn("column is not supported on composite filters; it is always -1");
        }
        self.column.get().unwrap_or(-1).into()
    }

    /// Qt tells of the switches after their effect, and of the values before.
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot < filter::ENABLED || slot == composite::FILTERS && o.is_class(&COMPOSITE) {
            return Some(v);
        }
        // A property that a document declares on the filter.
        if slot >= o.ty().class.slot_count() {
            return Some(v);
        }
        if slot == filter::COLUMN {
            if o.is_class(&COMPOSITE) {
                o.warn("column cannot be set on composite filters, the value will be ignored");
                return None;
            }
            let column = v.number() as i32;
            if self.column.replace(Some(column)).unwrap_or(-1) == column {
                return None;
            }
        } else if o.is_class(&REG_EXP_FILTER) && slot == reg_exp::REG_EXP {
            if !o.state::<Pattern>()?.set(o, &v) {
                return None;
            }
        } else {
            let v = plain(o, v);
            let old = o.get(slot);
            let limit = o.is_class(&RANGE_FILTER) && matches!(slot, range::MINIMUM | range::MAXIMUM);
            let value = o.is_class(&VALUE_FILTER) && slot == value::VALUE;
            let same = if limit {
                Limit::of(&old).same(&Limit::of(&v))
            } else if value && !matches!(old, Value::Undefined | Value::Null) && !v.is_nullish() {
                equal(&old, &v)
            } else {
                old.same(&v)
            };
            if same {
                return None;
            }
            o.set_quiet(slot, v.clone());
            // Without a word, and until the next change the rows stay.
            if value && matches!(v, Value::Undefined) {
                return None;
            }
        }
        let switch = matches!(slot, filter::ENABLED | filter::INVERTED | filter::COLUMN);
        if !switch {
            o.announce(slot);
        }
        if slot == filter::ENABLED {
            o.emit(filter::INVALIDATE_CACHE, &[Value::Object(o.clone())]);
        }
        o.emit(filter::INVALIDATE_MODEL, &[]);
        if switch {
            o.announce(slot);
        }
        None
    }

    fn list_changed(&self, o: &Obj, slot: Slot) {
        if !o.is_class(&COMPOSITE) || slot != composite::FILTERS {
            return;
        }
        let me = o.downgrade();
        self.links.renew(&o.objects(slot), filter::INVALIDATE_MODEL, move |_| {
            if let Some(o) = me.upgrade() {
                o.emit(filter::INVALIDATE_MODEL, &[]);
            }
        });
        o.emit(filter::INVALIDATE_MODEL, &[]);
    }
}

/// Whether a filter lets a row through. `None` for one without a say: switched off, or made of none that has any.
pub(super) fn accepts(f: &Obj, s: &Source, row: usize) -> Option<bool> {
    if f.is_destroyed() || !f.flag(filter::ENABLED) {
        return None;
    }
    let state = f.state::<Filter>()?;
    let fits = if f.is_class(&COMPOSITE) {
        let any = f.is_class(&ANY_OF);
        let all = f.objects(composite::FILTERS);
        let mut said = all.iter().filter_map(|c| accepts(c, s, row)).peekable();
        said.peek()?;
        if any { said.any(|b| b) } else { said.all(|b| b) }
    } else {
        // Without a column, any of them will do.
        match state.column.get().filter(|c| *c >= 0) {
            Some(c) => state.fits(f, s, row, c as usize),
            None => (0..s.columns).any(|c| state.fits(f, s, row, c)),
        }
    };
    Some(fits != f.flag(filter::INVERTED))
}

impl Filter {
    fn fits(&self, f: &Obj, s: &Source, row: usize, column: usize) -> bool {
        if f.is_class(&FUNCTION_FILTER) {
            return self.call(f, s, row, column);
        }
        let Some(role) = self.told.role(s, Atom::new(&f.string(role::NAME))) else { return false };
        let v = s.cell(row, column, Some(role));
        if f.is_class(&RANGE_FILTER) {
            let (from, to) = (Limit::of(&f.get(range::MINIMUM)), Limit::of(&f.get(range::MAXIMUM)));
            return from.allows(&v, Ordering::Greater) && to.allows(&v, Ordering::Less);
        }
        if matches!(v, Value::Undefined) {
            return false;
        }
        if f.is_class(&VALUE_FILTER) {
            return match f.get(value::VALUE) {
                Value::Undefined => false,
                Value::Null => true,
                wanted => equal(&v, &wanted),
            };
        }
        f.state::<Pattern>().is_some_and(|p| p.fits(f, &text(&v)))
    }

    /// Asks the function `filter`, whose parameters are named after roles.
    fn call(&self, f: &Obj, s: &Source, row: usize, column: usize) -> bool {
        let Some(Member::Method(i)) = f.member(Atom::new("filter")) else { return true };
        let MethodInfo::Qml { func, doc, .. } = f.ty().methods[i as usize] else { return true };
        let mut args = Vec::new();
        let Some(filter) = f.ty().docs[doc as usize].unit().outline(func) else { return true };
        for p in &filter.params {
            let name = Atom::new(p.name);
            let Some(role) = s.role(name) else {
                if self.told.note(s.object, name) {
                    f.warn(&format!("Parameter specified in the filter method \"{name}\" doesn't exist in the model"));
                }
                return true;
            };
            args.push(s.cell(row, column, Some(role)));
        }
        f.call_method(i, &args).map(|v| v.truthy()).unwrap_or_else(|e| {
            f.engine().warn(&e);
            false
        })
    }
}

/// What an exclusive limit was made of.
pub(super) fn limit(o: &Obj) -> Option<Value> {
    o.is_class(&BOUNDARY).then(|| o.get(boundary::VALUE))
}

/// One end of a range.
struct Limit {
    value: Value,
    exclusive: bool,
}

impl Limit {
    fn of(v: &Value) -> Self {
        match v.as_object().and_then(|o| limit(&o)) {
            Some(value) => Self { value, exclusive: true },
            None => Self { value: v.clone(), exclusive: false },
        }
    }

    fn same(&self, o: &Self) -> bool {
        self.exclusive == o.exclusive && self.value.same(&o.value)
    }

    /// Whether `v` is on the side of the limit where the range is.
    fn allows(&self, v: &Value, side: Ordering) -> bool {
        if self.value.is_nullish() {
            return true;
        }
        if matches!(v, Value::Undefined) {
            return false;
        }
        let at = compare(v, &self.value);
        at == side || at == Ordering::Equal && !self.exclusive
    }
}

#[derive(Default)]
struct Pattern(RefCell<Option<JsRef>>);

impl Pattern {
    /// `false` when it is the one there was.
    fn set(&self, o: &Obj, v: &Value) -> bool {
        let Value::Js(r) = v else { return false };
        let js = o.engine().js();
        let parts = |r: &JsRef| {
            // A match is asked for once a text, from its start.
            let flags = js.get(r, "flags").text().replace(['g', 'y'], "");
            (js.get(r, "source").text(), flags)
        };
        let (source, flags) = parts(r);
        if source.is_empty()
            || self.0.borrow().as_ref().is_some_and(|old| parts(old) == (source.clone(), flags.clone()))
        {
            return false;
        }
        let Value::Js(new) = js.regexp(&source, &flags) else { return false };
        self.0.replace(Some(new));
        true
    }

    fn fits(&self, o: &Obj, text: &Rc<str>) -> bool {
        if text.is_empty() {
            return false;
        }
        let Some(r) = self.0.borrow().clone() else { return true };
        let e = o.engine();
        let test = e.js().get(&r, "test");
        e.call(&test, &Value::Js(r), &[Value::String(text.clone())]).is_ok_and(|v| v.truthy())
    }
}

impl Native for Pattern {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot != reg_exp::REG_EXP {
            return Value::Undefined;
        }
        self.0.borrow().clone().map_or_else(|| o.engine().js().regexp("(?:)", ""), Value::Js)
    }
}
