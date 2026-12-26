//! What reads and writes ask of each property of a type, in four bytes. The interpreter, compiled expressions and
//! native code all look here; [`PropInfo`] has the rest, for linking, conversions and messages.

use std::cell::OnceCell;
use std::mem::discriminant;
use std::rc::Rc;

use super::{Def, PropInfo, PropTy, Slot, Table, Ty, initial};
use crate::Value;

#[derive(Clone, Copy)]
pub struct Brief {
    pub flags: u16,
    pub kind: Kept,
    /// The number of the default, and whether a document declares the property.
    default: u8,
}

// A type of a hundred properties fits in seven cache lines.
const _: () = assert!(size_of::<Brief>() == 4);

const DECLARED: u8 = 1 << 7;
/// No default that objects can share.
const NONE: u8 = DECLARED - 1;

/// The types whose own values are stored as they are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kept {
    Real,
    /// Whole numbers, and enums.
    Int,
    Bool,
    String,
    Color,
    Url,
    /// Anything, but not everything as it is: `undefined` may reset it.
    Var,
    Other,
}

impl Brief {
    fn of(p: &PropInfo, defaults: &Defaults) -> Self {
        let kind = match p.ty {
            PropTy::Native(Ty::Real) => Kept::Real,
            PropTy::Native(Ty::Int | Ty::Enum(_)) | PropTy::QmlEnum => Kept::Int,
            PropTy::Native(Ty::Bool) => Kept::Bool,
            PropTy::Native(Ty::String) => Kept::String,
            PropTy::Native(Ty::Color) => Kept::Color,
            PropTy::Native(Ty::Url) => Kept::Url,
            PropTy::Native(Ty::Var) if !p.is_model() => Kept::Var,
            _ => Kept::Other,
        };
        let declared = if matches!(p.default, Def::Declared) { DECLARED } else { 0 };
        Self { flags: p.flags, kind, default: declared | defaults.number(p) }
    }

    #[inline]
    pub fn has(self, f: u16) -> bool {
        self.flags & f != 0
    }

    /// By a document.
    #[inline]
    pub fn declared(self) -> bool {
        self.default & DECLARED != 0
    }

    /// The value as the property stores it, if that takes neither code nor thought. Or the same value again.
    #[inline]
    pub(crate) fn takes(self, v: Value) -> Result<Value, Value> {
        match (self.kind, v) {
            (Kept::Real, v @ Value::Number(_))
            | (Kept::Bool, v @ Value::Bool(_))
            | (Kept::String, v @ Value::String(_))
            | (Kept::Color, v @ Value::Color(_)) => Ok(v),
            (Kept::Int, Value::Number(n)) => Ok(Value::Number(f64::from(crate::coerce::to_int32(n)))),
            (Kept::Var, v) if !matches!(v, Value::Undefined | Value::Js(_) | Value::Live(_)) => Ok(v),
            (_, v) => Err(v),
        }
    }
}

/// By slot. The part of the native class is shared by all types made from it, as in [`Table`]. What documents declare
/// is in one piece for all levels.
pub(super) struct Briefs {
    native: Rc<[Brief]>,
    own: Rc<[Brief]>,
    defaults: Rc<Defaults>,
}

impl Briefs {
    pub fn new(props: &Table<PropInfo>, base: Option<(&Table<PropInfo>, &Self)>) -> Self {
        let defaults = DEFAULTS.with(Rc::clone);
        let of = |list: &mut dyn Iterator<Item = &PropInfo>| list.map(|p| Brief::of(p, &defaults)).collect();
        let count = props.native.len();
        let native = match base {
            Some((b, briefs)) if b.shares_native(props) => briefs.native.clone(),
            _ => of(&mut props.native.iter()),
        };
        let own = match base {
            Some((b, briefs)) if b.shares_suffix(props) && briefs.native.len() == count => briefs.own.clone(),
            _ => of(&mut (count..props.len()).map(|i| &props[i])),
        };
        Self { native, own, defaults }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.native.len() + self.own.len()
    }

    #[inline]
    pub fn get(&self, slot: Slot) -> Brief {
        self.native.get(slot).copied().unwrap_or_else(|| self.own[slot - self.native.len()])
    }

    #[inline]
    pub fn default(&self, slot: Slot) -> Option<&Value> {
        self.defaults.0.get(usize::from(self.get(slot).default & !DECLARED))?.get()
    }
}

/// The values that properties start with, each once for all types: they are few, and most are zero, `false` or empty.
struct Defaults([OnceCell<Value>; NONE as usize]);

thread_local! {
    static DEFAULTS: Rc<Defaults> = Rc::new(Defaults([const { OnceCell::new() }; NONE as usize]));
}

pub(crate) fn ready_defaults() {
    DEFAULTS.with(|_| ());
}

impl Defaults {
    /// Lists need their owner, arrays have identity, and fonts depend on the application at first use. Those have no
    /// number, nor has what finds the table full.
    fn number(&self, p: &PropInfo) -> u8 {
        if matches!(p.ty, PropTy::ListOf(_) | PropTy::Native(Ty::List(_) | Ty::Array | Ty::Seq(_) | Ty::Font)) {
            return NONE;
        }
        let value = initial(&p.ty, *p.default);
        let is = |v: &Value| match (v, &value) {
            // Not the same as a negative zero, and a NaN as good as another.
            (Value::Number(a), Value::Number(b)) => a.to_bits() == b.to_bits(),
            // Sizes of whole numbers equal those of others, but are printed and converted as their own type.
            (a, b) => discriminant(a) == discriminant(b) && a.same(b),
        };
        let at = self.0.iter().position(|v| v.get().is_none_or(is)).unwrap_or(self.0.len());
        if let Some(place) = self.0.get(at) {
            place.get_or_init(|| value);
        }
        at as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atom::Atom;
    use crate::types::{Type, flag};

    crate::class! { PAGE "Page", mod page {
        props {
            WIDTH "width": Ty::Real;
            BELOW "below": Ty::Real => Def::Num(-0.0);
            ROWS "rows": Ty::List("");
            HINT "hint": Ty::String => Def::Str("hint");
        }
    }}

    fn declared(name: &str, ty: Ty) -> PropInfo {
        PropInfo { name: Atom::new(name), ty: PropTy::Native(ty), default: &Def::Declared, flags: 0 }
    }

    #[test]
    fn types_share_what_they_inherit() {
        let native = Rc::new(Type::native(&PAGE, None));
        let mut a = Type::derived(Atom::new("A"), Some(native.clone()), &PAGE);
        let extra = a.add_prop(declared("extra", Ty::Int));
        let a = Rc::new(a);
        let same = Type::derived(Atom::new("Same"), Some(a.clone()), &PAGE);
        assert!(Rc::ptr_eq(&a.briefs().native, &native.briefs().native));
        assert!(Rc::ptr_eq(&same.briefs().own, &a.briefs().own));

        let mut b = Type::derived(Atom::new("B"), Some(a.clone()), &PAGE);
        let more = b.add_prop(declared("more", Ty::Var));
        b.props[page::WIDTH].flags |= flag::REQUIRED;
        assert_eq!((b.slot_count(), a.slot_count()), (more + 1, more));
        assert!(b.brief(page::WIDTH).has(flag::REQUIRED) && !a.brief(page::WIDTH).has(flag::REQUIRED));
        assert!(b.brief(extra).declared() && !b.brief(page::HINT).declared());
        assert_eq!([b.brief(extra).kind, b.brief(more).kind], [Kept::Int, Kept::Var]);
    }

    #[test]
    fn a_default_is_there_once_for_all_types() {
        let t = Type::native(&PAGE, None);
        let mut own = Type::derived(Atom::new("A"), None, &PAGE);
        let zero = own.add_prop(declared("zero", Ty::Int));
        assert!(std::ptr::eq(t.shared_default(page::WIDTH).unwrap(), own.shared_default(zero).unwrap()));
        let below = t.shared_default(page::BELOW).unwrap().number();
        assert!(below == 0.0 && below.is_sign_negative());
        assert!(t.shared_default(page::ROWS).is_none());
        let [size, whole] = [Ty::Size, Ty::IntSize].map(|ty| own.add_prop(declared("size", ty)));
        assert!(matches!(own.shared_default(size), Some(Value::Size(_))));
        assert!(matches!(own.shared_default(whole), Some(Value::IntSize(_))));
        assert!(matches!(t.shared_default(page::HINT), Some(Value::String(s)) if **s == *"hint"));
    }

    #[test]
    fn a_full_table_leaves_defaults_to_each_object() {
        let table = Defaults([const { OnceCell::new() }; NONE as usize]);
        let of = |n: usize| PropInfo { default: Box::leak(Box::new(Def::Num(n as f64))), ..declared("n", Ty::Real) };
        assert!((0..usize::from(NONE)).all(|n| usize::from(table.number(&of(n))) == n));
        assert_eq!(table.number(&of(500)), NONE);
        assert_eq!(table.number(&of(3)), 3);
    }
}
