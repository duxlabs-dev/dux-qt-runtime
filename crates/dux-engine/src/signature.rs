//! What Qt does with the arguments of a C++ function called from JavaScript: it picks one of the functions of that name
//! by them, and converts them to the types it declares.
//!
//! A native method declares its functions in its name, in the order Qt lists them:
//! `rgba(double,double,double)(double,double,double,double)`. One without them takes what it is given.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::coerce::{self, to_int32};
use crate::engine::Engine;
use crate::error::Error;
use crate::js::Shape;
use crate::object::Obj;
use crate::types::{Class, Def, Method, PropTy, Ty, initial};
use crate::value::Value;

pub(crate) type Args = SmallVec<[Value; 4]>;

/// The name, and the functions if they are declared.
pub(crate) fn split(declared: &'static str) -> (&'static str, &'static str) {
    declared.split_at(declared.find('(').unwrap_or(declared.len()))
}

/// The types of its parameters.
type Function = Box<[Param]>;

struct Param {
    ty: &'static str,
    kind: Kind,
    /// The class of the first object that was one of it.
    class: Cell<Option<&'static Class>>,
}

/// What most arguments are for, which goes without comparing the type's name.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Any,
    Double,
    Bool,
    String,
    Object,
    Other,
}

impl Param {
    fn new(ty: &'static str) -> Self {
        let kind = match ty {
            "QJSValue" | "QVariant" => Kind::Any,
            "double" => Kind::Double,
            "bool" => Kind::Bool,
            "QString" => Kind::String,
            _ if ty.ends_with('*') => Kind::Object,
            _ => Kind::Other,
        };
        Self { ty, kind, class: Cell::default() }
    }

    /// Whether the value is of the type already.
    #[inline]
    fn is_of(&self, v: &Value) -> bool {
        match (self.kind, v) {
            (Kind::Double, Value::Number(_)) | (Kind::Bool, Value::Bool(_)) | (Kind::String, Value::String(_)) => true,
            (Kind::Object, Value::Object(o)) => {
                self.class.get().is_some_and(|c| o.is_class(c)) || {
                    let found = class_of(o, self.ty);
                    self.class.set(found.or(self.class.get()));
                    found.is_some()
                }
            }
            _ => false,
        }
    }

    fn distance(&self, e: &Engine, v: &Value) -> u32 {
        if self.is_of(v) { 0 } else { distance(e, self.ty, v) }
    }

    /// Whether the value is given on as it is.
    #[inline]
    fn takes(&self, v: &Value) -> bool {
        self.is_of(v) || (self.kind == Kind::Any && !matches!(v, Value::Url(_)))
    }

    #[inline]
    fn converted(&self, e: &Engine, at: usize, v: &Value) -> Result<Value, Error> {
        if self.takes(v) { Ok(v.clone()) } else { converted(e, at, self.ty, v) }
    }
}

thread_local! {
    static KNOWN: RefCell<FxHashMap<usize, Rc<[Function]>>> = RefCell::default();
}

pub(crate) fn ready() {
    KNOWN.with(|_| ());
}

/// The functions a method declares, taken apart at its first call.
fn functions(method: &'static Method) -> Rc<[Function]> {
    KNOWN.with_borrow_mut(|known| {
        let read = || {
            let all = split(method.name).1.split_terminator(')');
            all.map(|f| f[1..].split_terminator(',').map(Param::new).collect()).collect()
        };
        known.entry(std::ptr::from_ref(method) as usize).or_insert_with(read).clone()
    })
}

/// The arguments as the function that takes them gets them. `None` when that is just as they are.
pub(crate) fn arguments(o: &Obj, name: Atom, method: &'static Method, args: &[Value]) -> Result<Option<Args>, Error> {
    let e = o.engine();
    let functions = functions(method);
    let most = functions.iter().map(|f| f.len()).max().unwrap_or_default();
    // Of all objects only `Qt` minds.
    let minds = o.is_class(&crate::builtin::QT);
    if minds && args.len() > most {
        return Err(Error::new("Too many arguments"));
    }
    let mut defined = args.len();
    let function = if let [one] = &functions[..] {
        if one.len() > args.len() {
            return Err(Error::new("Insufficient arguments"));
        }
        one
    } else {
        defined = args.iter().rposition(|v| !matches!(v, Value::Undefined)).map_or(0, |i| i + 1);
        let rank = |f: &Function| (f.len() > defined, Reverse(f.len()));
        let fitting = || functions.iter().filter(|f| f.len() <= args.len());
        let mut best = None;
        for f in fitting() {
            let rank = rank(f);
            best = match best {
                Some((known, _, _)) if known < rank => best,
                Some((known, first, _)) if known == rank => Some((known, first, false)),
                _ => Some((rank, f, true)),
            };
        }
        // Only several with as many parameters depend on what the values are.
        match best {
            Some((_, only, true)) => only,
            Some((best, first, false)) => {
                let alike = fitting().filter(|f| rank(f) == best);
                let far = |f: &&Function| {
                    let far = || f.iter().zip(args).map(|(p, v)| p.distance(e, v));
                    (far().max(), far().sum::<u32>())
                };
                alike.min_by_key(far).unwrap_or(first)
            }
            None => {
                let all = split(method.name).1.split_terminator(')').map(|f| format!("    {name}({})", &f[1..]));
                let all = all.collect::<Vec<_>>().join("\n");
                return Err(Error::new(format!("Unable to determine callable overload.  Candidates are:\n{all}")));
            }
        }
    };
    let takes = function.len();
    if defined > takes {
        if minds {
            return Err(Error::new("Too many arguments"));
        }
        too_many(e, args.len() - takes);
    }
    if takes == args.len() && function.iter().zip(args).all(|(p, v)| p.takes(v)) {
        return Ok(None);
    }
    function.iter().zip(args).enumerate().map(|(i, (p, v))| p.converted(e, i, v)).collect::<Result<_, _>>().map(Some)
}

/// How far a value is from a type. Only the order matters.
fn distance(e: &Engine, ty: &str, v: &Value) -> u32 {
    const NOT: u32 = 10;
    let shape = if let Value::Js(r) = v { Some(e.js().shape(r)) } else { None };
    match (ty, v) {
        ("QJSValue" | "QVariant", _) => 5,
        ("QUrl", Value::Url(_)) => 0,
        ("QUrl", Value::String(_)) => 2,
        ("QString", Value::Url(_) | Value::Date(_) | Value::Font(_)) => 1,
        ("QString", _) if shape == Some(Shape::Date) => 1,
        ("QVariantList", Value::Array(_) | Value::List(_)) => 0,
        ("QVariantList", _) if shape == Some(Shape::Array) => 0,
        ("QByteArray", Value::Js(r)) if e.js().buffer(r).is_some() => 0,
        ("int" | "float", Value::Number(_)) => 1,
        ("QDateTime", Value::Date(_)) => 0,
        ("QDate" | "QTime", Value::Date(_)) => 1,
        ("QDateTime", _) if shape == Some(Shape::Date) => 0,
        ("QDate" | "QTime", _) if shape == Some(Shape::Date) => 1,
        ("QLocale", Value::Js(r)) if crate::locale::is(e, r) => 0,
        (_, Value::Null) if ty.ends_with('*') => 0,
        (_, Value::Object(o)) if ty.ends_with('*') => u32::from(!is(o, ty)) * NOT,
        (_, Value::Number(_) | Value::Bool(_)) if ty.contains("::") => 2,
        _ => match value_type(ty) {
            Some(ty) if coerce::describe(e, v, false) == coerce::type_name(e, &PropTy::Native(ty)) => 0,
            Some(_) if !primitive(v) => 5,
            _ => NOT,
        },
    }
}

fn primitive(v: &Value) -> bool {
    use Value::{Bool, Null, Number, String, Undefined, Url};
    matches!(v, Undefined | Null | Bool(_) | Number(_) | String(_) | Url(_))
}

fn value_type(ty: &str) -> Option<Ty> {
    Some(match ty {
        "QPointF" => Ty::Point,
        "QSizeF" => Ty::Size,
        "QRectF" => Ty::Rect,
        "QVector2D" => Ty::Vec2,
        "QVector3D" => Ty::Vec3,
        "QVector4D" => Ty::Vec4,
        "QQuaternion" => Ty::Quat,
        "QMatrix4x4" => Ty::Matrix,
        _ => return None,
    })
}

/// Whether the object is of the class that `const QQuickItem*` points to.
fn is(o: &Obj, ty: &str) -> bool {
    class_of(o, ty).is_some()
}

/// That class, if the object is of it.
fn class_of(o: &Obj, ty: &str) -> Option<&'static Class> {
    let class = ty.trim_start_matches("const ").trim_end_matches('*');
    if class == "QObject" {
        Some(&crate::builtin::QT_OBJECT)
    } else {
        o.ty().class.chain().find(|c| c.qt_name() == class)
    }
}

pub(crate) fn number(e: &Engine, v: &Value) -> f64 {
    if let Value::Js(_) = v { e.js().number(v) } else { v.number() }
}

fn converted(e: &Engine, at: usize, ty: &str, v: &Value) -> Result<Value, Error> {
    let number = |v: &Value| number(e, v);
    Ok(match (ty, v) {
        // It holds no value types of Qt's that JavaScript has objects of its own for.
        ("QJSValue", Value::Url(_)) => return Err(refused(e, at, ty, v)),
        ("double" | "float", _) => Value::Number(number(v)),
        ("bool", _) => Value::Bool(v.truthy()),
        ("QString", _) => Value::String(e.js().text(v)),
        ("QUrl", Value::Url(_)) => v.clone(),
        ("QUrl", Value::String(s)) => Value::Url(s.clone()),
        ("QUrl", _) => return Err(refused(e, at, ty, v)),
        ("QLocale", Value::Js(r)) if crate::locale::is(e, r) => v.clone(),
        ("QLocale", _) => return Err(refused(e, at, ty, v)),
        (
            "QVariantList",
            Value::Undefined
            | Value::Null
            | Value::Object(_)
            | Value::Point(_)
            | Value::Size(_)
            | Value::Rect(_)
            | Value::Vec2(_)
            | Value::Vec3(_)
            | Value::Vec4(_)
            | Value::Quat(_)
            | Value::Matrix(_),
        ) => return Err(refused(e, at, ty, v)),
        ("QVariantList", Value::Array(_) | Value::List(_)) => v.clone(),
        ("QVariantList", Value::Js(r)) if e.js().shape(r) == Shape::Array => v.clone(),
        ("QVariantList", _) => Value::Array(Rc::default()),
        ("QObject*", Value::Type(_)) => Value::Null,
        (_, Value::Undefined | Value::Null) if ty.ends_with('*') => Value::Null,
        (_, Value::Object(o)) if ty.ends_with('*') && is(o, ty) => v.clone(),
        _ if ty.ends_with('*') => return Err(refused(e, at, ty, v)),
        // Enums.
        _ if ty == "int" || ty.contains("::") => Value::Number(f64::from(to_int32(number(v)))),
        _ => match value_type(ty) {
            Some(of) if primitive(v) => {
                coerce::not_built(e, of, &e.js().text(v));
                return Err(refused(e, at, ty, v));
            }
            Some(of) => {
                let of = PropTy::Native(of);
                coerce::to(e, &of, v.clone()).unwrap_or_else(|_| initial(&of, Def::Zero))
            }
            None => v.clone(),
        },
    })
}

/// Whether [`told`] would give `v` itself.
#[inline]
pub(crate) fn is_told_as_it_is(ty: &PropTy, v: &Value) -> bool {
    match (ty, v) {
        (PropTy::Native(Ty::Int), Value::Number(n)) => f64::from(*n as i32).to_bits() == n.to_bits(),
        (PropTy::Native(Ty::Real), Value::Number(_))
        | (PropTy::Native(Ty::Bool), Value::Bool(_))
        | (PropTy::Native(Ty::String), Value::String(_))
        | (PropTy::Native(Ty::Var), _) => true,
        (PropTy::Object(want), Value::Object(o)) => !o.is_destroyed() && crate::types::Type::accepts(*want, o.ty()),
        _ => false,
    }
}

/// What the handlers of a signal get for an argument. One that isn't of the type is told, and is empty then.
pub(crate) fn told(e: &Engine, at: usize, ty: &PropTy, v: &Value) -> Value {
    let fits = match (ty, v) {
        (PropTy::Native(Ty::List(_)) | PropTy::ListOf(_), Value::List(_)) => Ok(v.clone()),
        (PropTy::Native(Ty::List(_)) | PropTy::ListOf(_), _) => Err(Value::Null),
        (PropTy::Native(Ty::Object(_) | Ty::Group(_) | Ty::Component) | PropTy::Object(_), Value::Undefined) => {
            Ok(Value::Null)
        }
        (PropTy::Native(Ty::Object(_) | Ty::Group(_) | Ty::Component) | PropTy::Object(_), _) => {
            coerce::to(e, ty, v.clone()).map_err(|_| Value::Null)
        }
        (PropTy::QmlEnum, _) => coerce::as_argument(e, Ty::Int, v),
        (PropTy::Native(ty), _) => coerce::as_argument(e, *ty, v),
    };
    fits.unwrap_or_else(|empty| {
        tell_refused(e, at, &coerce::type_name(e, ty), v);
        e.warn(&Error::new("Passing incompatible arguments to signals is not supported."));
        empty
    })
}

/// Tells of an argument that can't be converted, and where. The error to throw doesn't.
pub(crate) fn refused(e: &Engine, at: usize, ty: &str, v: &Value) -> Error {
    tell_refused(e, at, ty, v);
    Error::new("TypeError: Passing incompatible arguments to C++ functions from JavaScript is not allowed.")
}

fn tell_refused(e: &Engine, at: usize, ty: &str, v: &Value) {
    let text = format!("Could not convert argument {at} from {} to {ty}", e.js().text(v));
    e.warn(&Error::new(quoted(&text)));
    for (name, place) in crate::console::frames(&e.js().trace()) {
        e.warn(&Error::new(format!("\t {}", quoted(&format!("{name}@{place}")))));
    }
}

pub(crate) fn too_many(e: &Engine, extra: usize) {
    if let Some((name, place)) = crate::console::frames(&e.js().trace()).next() {
        e.warn(&Error::new(format!("{name}@{place}")));
    }
    e.warn(&Error::new(format!("Too many arguments, ignoring {extra}")));
}

/// As Qt's debug output prints a string.
pub(crate) fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if c.is_control() => out += &format!("\\u{:04X}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}
