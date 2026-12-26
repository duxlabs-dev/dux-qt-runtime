//! The sorters of a `SortFilterProxyModel`.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use icu_collator::options::{AlternateHandling, CollatorOptions, Strength};
use icu_collator::preferences::CollationNumericOrdering;
use icu_collator::{CollatorBorrowed, CollatorPreferences};

use super::filters::{Source, Told, compare, text};
use crate::atom::Atom;
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::object::Obj;
use crate::types::{Member, MethodInfo, Native, ObjTy, PropTy, Slot, Ty};
use crate::value::Value;

class! {
    pub SORTER "SorterBase": QT_OBJECT, mod sorter {
        qt: "QQmlSorterBase";
        kind: Kind::Abstract("");
        state: |_| Rc::new(Sorter::default());
        props {
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            ORDER "sortOrder": Ty::Int, flag::FINAL;
            PRIORITY "priority": Ty::Int, flag::FINAL => Def::Num(2_147_483_647.0);
            COLUMN "column": Ty::Int, flag::FINAL;
        }
        signals {
            INVALIDATE_MODEL "invalidateModel";
            INVALIDATE_CACHE "invalidateCache"("filter");
        }
        methods { "invalidate" => |o, _| { invalidate(o); Ok(Value::Undefined) }; }
    }
}

class! {
    ROLE_SORTER "RoleSorter": SORTER, mod role {
        props { NAME "roleName": Ty::String => Def::Str("display"); }
    }
}

class! {
    STRING_SORTER "StringSorter": ROLE_SORTER, mod string {
        state: |_| Rc::new(Words::default());
        props {
            CASE "caseSensitivity": Ty::Int => Def::Num(1.0);
            IGNORE_PUNCTUATION "ignorePunctuation": Ty::Bool;
            LOCALE "locale": Ty::Var, flag::COMPUTED;
            NUMERIC "numericMode": Ty::Bool;
        }
    }
}

class! { FUNCTION_SORTER "FunctionSorter": SORTER, mod function { state: |_| Rc::new(Asked::default()); } }

pub(super) const TYPES: &[(&str, &crate::types::Class)] = &[
    ("SorterBase", &SORTER),
    ("RoleSorter", &ROLE_SORTER),
    ("StringSorter", &STRING_SORTER),
    ("FunctionSorter", &FUNCTION_SORTER),
];

fn invalidate(o: &Obj) {
    o.emit(sorter::INVALIDATE_CACHE, &[Value::Object(o.clone())]);
    o.emit(sorter::INVALIDATE_MODEL, &[]);
}

#[derive(Default)]
struct Sorter {
    told: Told,
}

impl Native for Sorter {
    /// Qt tells of the common properties after their effect, and of the others before.
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot < sorter::ENABLED || slot >= o.ty().class.slot_count() {
            return Some(v);
        }
        if o.is_class(&STRING_SORTER) && slot == string::LOCALE {
            o.state::<Words>()?.locale.replace(Some(v));
        } else if o.get(slot).same(&v) {
            return None;
        } else {
            o.set_quiet(slot, v);
        }
        if let Some(w) = o.state::<Words>() {
            w.collator.take();
        }
        let common = slot <= sorter::COLUMN;
        if !common {
            o.announce(slot);
        }
        invalidate(o);
        if common {
            o.announce(slot);
        }
        None
    }
}

pub(super) fn attached(o: &Obj) {
    if let Some(s) = o.state::<Sorter>() {
        s.told.forget();
    }
}

/// The type of the first value decides how the two compare. Those without a value go last.
fn less(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Undefined, _) => false,
        (_, Value::Undefined) => true,
        (Value::Number(x), y) => {
            let y = if matches!(y, Value::Date(_)) { 0.0 } else { y.number() };
            *x < if y.is_nan() { 0.0 } else { y }
        }
        _ => compare(a, b) == Ordering::Less,
    }
}

/// How a sorter orders two rows.
pub(super) fn order(o: &Obj, s: &Source, a: usize, b: usize) -> Ordering {
    let column = usize::try_from(o.num(sorter::COLUMN) as i32).unwrap_or(usize::MAX);
    let at = if let Some(asked) = o.state::<Asked>() {
        asked.order(o, s, column, a, b)
    } else {
        let Some(state) = o.state::<Sorter>() else { return Ordering::Equal };
        let role = state.told.role(s, Atom::new(&o.string(role::NAME)));
        if column >= s.columns {
            return Ordering::Equal;
        }
        let (x, y) = (s.cell(a, column, role), s.cell(b, column, role));
        match o.state::<Words>() {
            Some(w) => w.order(o, &text(&x), &text(&y)),
            None if less(&x, &y) => Ordering::Less,
            None if less(&y, &x) => Ordering::Greater,
            None => Ordering::Equal,
        }
    };
    if o.num(sorter::ORDER) == 1.0 { at.reverse() } else { at }
}

/// Texts in the order of a language.
#[derive(Default)]
struct Words {
    locale: RefCell<Option<Value>>,
    /// Outer `None` until it is needed, inner for the C locale.
    collator: RefCell<Option<Option<Rc<CollatorBorrowed<'static>>>>>,
}

impl Native for Words {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot != string::LOCALE {
            return Value::Undefined;
        }
        if let Some(l) = self.locale.borrow().as_ref() {
            return l.clone();
        }
        let e = o.engine();
        let qt = e.global("Qt").and_then(|q| q.as_object());
        let c = qt.and_then(|q| e.invoke(&q, "locale", &[Value::str("C")])).and_then(Result::ok).unwrap_or_default();
        self.locale.replace(Some(c.clone()));
        c
    }
}

impl Words {
    fn order(&self, o: &Obj, a: &str, b: &str) -> Ordering {
        let known = self.collator.borrow().clone();
        let collator = known.unwrap_or_else(|| {
            let c = self.make(o).map(Rc::new);
            self.collator.replace(Some(c.clone()));
            c
        });
        if let Some(c) = collator {
            return c.compare(a, b);
        }
        // The C locale knows of case alone.
        if o.num(string::CASE) == 0.0 {
            return a.to_lowercase().encode_utf16().cmp(b.to_lowercase().encode_utf16());
        }
        a.encode_utf16().cmp(b.encode_utf16())
    }

    fn make(&self, o: &Obj) -> Option<CollatorBorrowed<'static>> {
        let e = o.engine();
        let locale = match self.locale.borrow().as_ref() {
            Some(Value::Js(r)) => crate::locale::resolve(e, Some(r), "LC_COLLATE"),
            _ => return None,
        };
        let mut prefs = CollatorPreferences::from(crate::locale::unicode(&locale)?);
        if o.flag(string::NUMERIC) {
            prefs.numeric_ordering = Some(CollationNumericOrdering::True);
        }
        let mut options = CollatorOptions::default();
        options.strength = Some(if o.num(string::CASE) == 0.0 { Strength::Secondary } else { Strength::Tertiary });
        if o.flag(string::IGNORE_PUNCTUATION) {
            options.alternate_handling = Some(AlternateHandling::Shifted);
        }
        icu_collator::Collator::try_new(prefs, options).ok()
    }
}

/// The function `compare`, which gets two objects with the roles of the rows as properties.
#[derive(Default)]
struct Asked(RefCell<Option<Compare>>);

#[derive(Clone)]
struct Compare {
    method: u32,
    /// `None` for other than objects, which hold no roles.
    rows: Option<(Obj, Obj)>,
}

impl Native for Asked {
    fn complete(&self, o: &Obj) {
        match Compare::of(o) {
            Ok(c) => *self.0.borrow_mut() = c,
            Err(why) => o.warn(&why),
        }
    }
}

impl Compare {
    fn of(o: &Obj) -> Result<Option<Self>, String> {
        let method = |name: &str| match o.member(Atom::new(name)) {
            Some(Member::Method(i)) => match o.ty().methods[i as usize] {
                MethodInfo::Qml { func, doc, .. } => Some((i, func, doc)),
                MethodInfo::Native { .. } => None,
            },
            _ => None,
        };
        let (name, (method, func, doc)) = match (method("compare"), method("sort")) {
            (Some(m), _) => ("compare", m),
            (None, Some(m)) => {
                o.warn(
                    "The 'sort' method is deprecated and will be removed in a future version. Rename it to 'compare'.",
                );
                ("sort", m)
            }
            _ => return Ok(None),
        };
        let fail = |what: &str| Err(format!("\"{name}\" {what}"));
        let e = o.engine();
        let doc = &o.ty().docs[doc as usize];
        let s = doc.signature(e, func).map_err(|mut e| std::mem::take(&mut e.message))?;
        let [a, b] = &s.params[..] else { return fail("requires two parameters.") };
        let (Some(a), Some(b)) = (a, b) else { return fail("parameters must be type annotated.") };
        if a != b {
            return fail("parameters need to have matching types.");
        }
        if s.returns != Some(PropTy::Native(Ty::Int)) {
            return fail("must return int data type.");
        }
        let row = || {
            let PropTy::Object(ty) = a else { return Ok(None) };
            let ty = match ty {
                ObjTy::Class(c) => e.native_type(c),
                ObjTy::Qml(origin) => e.qml_type(*origin).map_err(|mut e| std::mem::take(&mut e.message))?,
            };
            let made = crate::create::Making::start(e, &crate::create::Recipe::Type(ty), Some(o), None, None)
                .and_then(crate::create::Making::finish);
            made.map(Some).map_err(|_| format!("\"{name}\" could not create its parameter objects."))
        };
        let rows = row()?.zip(row()?);
        Ok(Some(Self { method, rows }))
    }
}

impl Asked {
    fn order(&self, o: &Obj, s: &Source, column: usize, a: usize, b: usize) -> Ordering {
        let Some(Compare { method, rows: Some((left, right)) }) = self.0.borrow().clone() else {
            return Ordering::Equal;
        };
        for (to, row) in [(&left, a), (&right, b)] {
            for (slot, p) in to.ty().props.iter().enumerate().skip(1) {
                if let Some(role) = s.role(p.name)
                    && let Err(e) = to.write(slot, s.cell(row, column, Some(role)))
                {
                    o.engine().warn(&e);
                }
            }
        }
        match o.call_method(method, &[Value::Object(left), Value::Object(right)]) {
            Ok(n) => n.number().partial_cmp(&0.0).unwrap_or(Ordering::Equal),
            Err(e) => {
                o.engine().warn(&e);
                Ordering::Equal
            }
        }
    }
}
