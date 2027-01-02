//! What a document keeps of its functions: only of those that ran.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use dux_qml::unit::{FunctionKind, Span, Unit};
use psychoscript::{Fit, Types};
use rustc_hash::FxHashMap;

use crate::Value;
use crate::atom::Atom;
use crate::context::{Found, TypeRef};
use crate::types::{Member, PropTy, Ty};

/// A function as calls need it, read from the unit at the first one.
#[derive(Default)]
pub struct Body {
    pub kind: FunctionKind,
    pub component: u32,
    pub params: u16,
    /// Annotated with types: parameters, and what it gives.
    pub typed_params: bool,
    /// Also of a function that only types its parameters, whose results Qt remarks on.
    pub typed_result: bool,
    /// The unit-wide number of its first free name.
    pub first: u32,
    /// Its program, which [`crate::link::Doc::program`] reads in place.
    pub native: Option<Span>,
    /// How poor the program's last runs were, then how long it has been resting.
    strain: Cell<u8>,
    /// Whether a handler names parameters of its signal that it doesn't declare, once it ran.
    pub(crate) names_parameters: Cell<Option<bool>>,
    pub(crate) signature: OnceCell<Box<Signature>>,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Body>() == 32);

/// The types a function is annotated with. A result of `void` is none.
pub(crate) struct Signature {
    pub params: Vec<Option<PropTy>>,
    pub returns: Option<PropTy>,
    void: bool,
    /// What the VM needs to call the function itself. `None` when it has too many parameters for that.
    pub fits: Option<Types>,
}

impl Signature {
    pub fn new(params: Vec<Option<PropTy>>, returns: Option<PropTy>, void: bool) -> Self {
        let fit = |ty: &Option<PropTy>| match ty {
            None | Some(PropTy::Native(Ty::Var)) => Fit::Any,
            Some(PropTy::Native(Ty::String)) => Fit::String,
            Some(PropTy::Native(Ty::Bool)) => Fit::Bool,
            Some(PropTy::Native(Ty::Real)) => Fit::Number,
            Some(PropTy::Native(Ty::Int)) => Fit::Int,
            _ => Fit::Ask,
        };
        let result = if void || returns.is_none() { Fit::Undefined } else { fit(&returns) };
        let fits = Types::new(result, params.iter().map(fit));
        Self { params, returns, void, fits }
    }

    /// Whether it declares no result.
    pub fn is_void(&self) -> bool {
        self.void || self.returns.is_none()
    }
}

impl Body {
    /// So many poor runs in a row more than good ones, and the VM does the next.
    const POOR: u8 = 4;

    /// Whether the program should run now. A function that keeps leaving its work to the VM belongs there as a whole,
    /// with one entry. Now and then the program gets another try, as what it works on may have been unusual.
    #[inline]
    pub(crate) fn takes(&self) -> bool {
        let strain = self.strain.get();
        strain < Self::POOR || self.rested(strain)
    }

    #[cold]
    fn rested(&self, strain: u8) -> bool {
        self.strain.set(strain.checked_add(1).unwrap_or(Self::POOR - 1));
        false
    }

    /// After a run of the program: whether the VM alone would have been cheaper.
    #[inline]
    pub(crate) fn learn(&self, poor: bool) {
        let strain = self.strain.get();
        if poor {
            self.strain.set(strain.saturating_add(1).min(Self::POOR));
        } else if strain > 0 && strain < Self::POOR {
            self.strain.set(strain - 1);
        }
    }

    /// The VM does the next runs.
    #[cold]
    pub(crate) fn rest(&self) {
        self.strain.set(Self::POOR);
    }

    pub fn typed(&self) -> bool {
        self.typed_params || self.typed_result
    }

    pub(crate) fn read(unit: &Unit, func: u32) -> Self {
        let Some(o) = unit.outline(func) else { return Self::default() };
        // Qt drops the types of a function that leaves one of its parameters without.
        let is_typed = o.params.iter().all(|p| p.ty.is_some());
        let is_void = o.returns.as_ref().is_some_and(|t| t.qualifier.is_none() && t.name == "void");
        // Nothing to convert or to remark on.
        let as_untyped = is_void && o.gives_nothing && o.params.is_empty() && !o.uses_arguments;
        Self {
            kind: o.kind,
            component: o.component,
            // JavaScript has no function of more than 65535 parameters either.
            params: o.params.len().try_into().unwrap_or(u16::MAX),
            typed_params: is_typed && !o.params.is_empty(),
            typed_result: is_typed && !as_untyped && (o.returns.is_some() || !o.params.is_empty()),
            first: unit.free_of(func).start,
            // It addresses free names by position, so that functions that compute the same share one.
            native: unit.span(func),
            strain: Cell::new(0),
            names_parameters: Cell::new((o.kind != FunctionKind::Handler).then_some(false)),
            signature: OnceCell::new(),
        }
    }
}

const PAGE: usize = 8;

/// Free names by their unit-wide number. The numbers of a function are next to each other, so that a page is there when
/// a function with a name on it ran.
pub(crate) struct Names {
    pages: Box<[OnceCell<Box<[Name; PAGE]>>]>,
    /// What [`Place::Held`] says the number of: each type and the like once for all functions that name it.
    held: RefCell<Vec<Found>>,
    /// What `Style.Side.Left` is, by the number of `Style` and the operation after it.
    pub enums: RefCell<FxHashMap<(u32, u32), i32>>,
}

#[derive(Default)]
struct Name {
    place: Cell<Place>,
    atom: Cell<Option<Atom>>,
}

// A page is a cache line.
const _: () = assert!(size_of::<Name>() * PAGE == 64);

/// Where a name was found. The common answers are here, beside the atom. Only the nearest component is
/// fixed. Further out a delegate's context can shadow the name on each use.
#[derive(Clone, Copy, Default)]
enum Place {
    #[default]
    Unknown,
    Direct(Direct),
    Held(u16),
}

#[derive(Clone, Copy)]
pub(crate) enum Direct {
    Scope(u16),
    Root(u16),
    Id(u16),
    Param(u16),
}

impl Direct {
    fn link(found: &Found) -> Option<Self> {
        Some(match *found {
            Found::Scope(Member::Prop(s)) => Self::Scope(s.try_into().ok()?),
            Found::Root { out: 0, member: Member::Prop(s) } => Self::Root(s.try_into().ok()?),
            Found::Id { out: 0, index } => Self::Id(index.try_into().ok()?),
            Found::Param(i) => Self::Param(i.try_into().ok()?),
            _ => return None,
        })
    }

    fn found(self) -> Found {
        match self {
            Self::Scope(s) => Found::Scope(Member::Prop(s.into())),
            Self::Root(s) => Found::Root { out: 0, member: Member::Prop(s.into()) },
            Self::Id(i) => Found::Id { out: 0, index: i.into() },
            Self::Param(i) => Found::Param(i.into()),
        }
    }
}

/// How many of what is held are compared with something new.
const COMPARED: usize = 64;

/// Whether one answer does for both. Values are not compared: some are equal and still not the same.
fn alike(a: &Found, b: &Found) -> bool {
    match (a, b) {
        (Found::Type(a), Found::Type(b)) => match (&**a, &**b) {
            (TypeRef::Type(a), TypeRef::Type(b)) => Rc::ptr_eq(a, b),
            (TypeRef::Namespace(a), TypeRef::Namespace(b)) => a == b,
            _ => false,
        },
        (Found::Scope(a), Found::Scope(b)) => a == b,
        (Found::Root { out: a, member: m }, Found::Root { out: b, member: n }) => (a, m) == (b, n),
        (Found::Id { out: a, index: i }, Found::Id { out: b, index: j }) => (a, i) == (b, j),
        (Found::Param(a), Found::Param(b)) => a == b,
        (Found::Script(a), Found::Script(b)) => a == b,
        (Found::Declared(a), Found::Declared(b)) => a == b,
        (Found::Dynamic, Found::Dynamic) | (Found::Replaced, Found::Replaced) => true,
        _ => false,
    }
}

impl Names {
    pub fn new(count: usize) -> Self {
        Self {
            pages: (0..count.div_ceil(PAGE)).map(|_| OnceCell::new()).collect(),
            held: RefCell::default(),
            enums: RefCell::default(),
        }
    }

    #[inline]
    fn at(&self, name: u32) -> &Name {
        let name = name as usize;
        &self.pages[name / PAGE].get_or_init(Box::default)[name % PAGE]
    }

    pub fn atom(&self, name: u32, unit: &Unit) -> Atom {
        let at = self.at(name);
        at.atom.get().unwrap_or_else(|| {
            let atom = Atom::new(unit.free(name).map_or("", |f| f.name.text()));
            at.atom.set(Some(atom));
            atom
        })
    }

    #[inline]
    pub fn found(&self, name: u32) -> Found {
        self.look(self.at(name).place.get())
    }

    #[inline]
    fn look(&self, place: Place) -> Found {
        match place {
            Place::Unknown => Found::Unknown,
            Place::Direct(d) => d.found(),
            Place::Held(i) => self.held.borrow()[usize::from(i)].clone(),
        }
    }

    #[inline]
    pub fn receiver(&self, name: u32, ctx: &crate::context::Ctx) -> Option<crate::Obj> {
        let Place::Held(i) = self.at(name).place.get() else { return None };
        let (out, index) = match &self.held.borrow()[usize::from(i)] {
            Found::Constant(Value::Object(o)) => return Some(o.clone()),
            Found::Id { out, index } => (*out, *index),
            _ => return None,
        };
        ctx.outer_id(name, out, index)
    }

    /// The type a name stands for, once it was found.
    #[inline]
    pub fn found_type(&self, name: u32) -> Option<Rc<TypeRef>> {
        let Place::Held(i) = self.at(name).place.get() else { return None };
        if let Found::Type(t) = &self.held.borrow()[usize::from(i)] { Some(t.clone()) } else { None }
    }

    #[inline]
    pub fn direct(&self, name: u32) -> Option<Direct> {
        if let Place::Direct(d) = self.at(name).place.get() { Some(d) } else { None }
    }

    pub fn set_found(&self, name: u32, f: Found) {
        self.at(name).place.set(match Direct::link(&f) {
            Some(d) => Place::Direct(d),
            None => self.hold(f),
        });
    }

    fn hold(&self, f: Found) -> Place {
        if matches!(f, Found::Unknown) {
            return Place::Unknown;
        }
        let mut held = self.held.borrow_mut();
        let known = held.iter().take(COMPARED).position(|h| alike(h, &f));
        // Without a number it is looked up each time.
        let Ok(at) = u16::try_from(known.unwrap_or(held.len())) else { return Place::Unknown };
        if known.is_none() {
            held.push(f);
        }
        Place::Held(at)
    }

    /// Whether one of these is a parameter.
    pub fn any_parameter(&self, names: std::ops::Range<u32>) -> bool {
        names.into_iter().any(|n| {
            let page = self.pages[n as usize / PAGE].get();
            page.is_some_and(|p| matches!(self.look(p[n as usize % PAGE].place.get()), Found::Param(_)))
        })
    }

    /// Forgets the types and values it found.
    pub fn unlink(&self) {
        self.enums.take();
        let old = self.held.take();
        for name in self.pages.iter().filter_map(OnceCell::get).flat_map(|p| p.iter()) {
            if let Place::Held(i) = name.place.get() {
                name.place.set(match &old[usize::from(i)] {
                    Found::Type(_) | Found::Constant(_) | Found::Global(_) => Place::Unknown,
                    f => self.hold(f.clone()),
                });
            }
        }
    }
}

#[test]
fn a_program_rests_after_poor_runs_and_gets_another_try() {
    let body = Body::default();
    let poor = |n| (0..n).for_each(|_| body.learn(true));
    poor(3);
    body.learn(false);
    poor(1);
    assert!(body.takes());
    poor(1);
    let rest = (0..1000).take_while(|_| !body.takes()).count();
    assert!((100..1000).contains(&rest), "{rest}");
    poor(1);
    assert!(!body.takes());
}

#[test]
fn names_that_stand_for_the_same_share_the_answer() {
    let names = Names::new(20);
    let of = |url: &str| Found::Type(Rc::new(TypeRef::Namespace(Atom::new(url))));
    names.set_found(0, of("Q"));
    names.set_found(17, of("Q"));
    names.set_found(1, of("T"));
    names.set_found(2, Found::Param(3));
    names.set_found(3, Found::Scope(Member::Prop(7)));
    names.set_found(4, Found::Scope(Member::Prop(1 << 20)));
    names.set_found(5, Found::Constant(crate::Value::Number(0.0)));
    names.set_found(6, Found::Constant(crate::Value::Number(-0.0)));
    assert_eq!(names.held.borrow().len(), 5);
    assert!(Rc::ptr_eq(&names.found_type(0).unwrap(), &names.found_type(17).unwrap()));
    assert!(matches!(names.found(6), Found::Constant(crate::Value::Number(n)) if n.is_sign_negative()));
    assert!(names.any_parameter(0..8) && !names.any_parameter(8..20));

    names.unlink();
    assert!(matches!(names.found(0), Found::Unknown) && matches!(names.found(5), Found::Unknown));
    assert!(matches!(names.found(2), Found::Param(3)));
    assert!(matches!(names.found(3), Found::Scope(Member::Prop(7))));
    assert!(matches!(names.found(4), Found::Scope(Member::Prop(n)) if n == 1 << 20));
    assert_eq!(names.held.borrow().len(), 1);
}
