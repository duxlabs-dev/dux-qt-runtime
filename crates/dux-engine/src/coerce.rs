//! Conversions of a value to a property's type, as an assignment in QML does them.

use std::borrow::Cow;
use std::rc::Rc;

use dux_scene::{Point, Rect, Size};
pub use psychoscript::to_int32;

use crate::atom::{Atom, known};
use crate::builtin;
use crate::engine::Engine;
use crate::js::Shape;
use crate::object::Obj;
use crate::types::{Class, Def, ObjTy, Origin, PropInfo, PropTy, Slot, Ty, Type, qt_class};
use crate::value::{Items, Value};
use crate::valuetype::parse_numbers;

mod unlike;
pub use unlike::pushed;
pub(crate) use unlike::{as_argument, not_built};

/// A typed function accepts JS primitives, including an omitted argument.
/// Property assignment and typed lists have different null and string rules.
pub(crate) fn for_call(engine: &Engine, ty: &PropTy, v: Value) -> Value {
    if let PropTy::Native(Ty::Seq(of)) = ty {
        let items = match &v {
            // The property's own.
            Value::Live(b) if b.list_of() == Some((**of, true)) => return v,
            Value::Live(b) if b.list_of().is_some_and(|(x, _)| x != **of) => Value::from(Vec::new()),
            _ => to_annotated(engine, ty, v.settled()),
        };
        return Value::Live(crate::js::Boxed::list(**of, items));
    }
    let v = if matches!(ty, PropTy::Native(Ty::Var)) { v } else { v.settled() };
    match (ty, &v) {
        (PropTy::Native(Ty::String), Value::Undefined | Value::Null | Value::Number(_)) => Value::String(v.text()),
        (PropTy::Native(Ty::Real), Value::Undefined) => Value::Number(f64::NAN),
        (PropTy::Native(Ty::Int), Value::Undefined | Value::Null) => Value::Number(0.),
        (PropTy::Native(Ty::Bool), Value::Undefined) => Value::Bool(false),
        _ => to_annotated(engine, ty, v),
    }
}

/// As the annotated parameters and results of functions do it: what doesn't fit becomes the type's default.
pub fn to_annotated(engine: &Engine, ty: &PropTy, v: Value) -> Value {
    match ty {
        PropTy::Native(t) if !matches!(t, Ty::Object(_) | Ty::Component | Ty::Group(_) | Ty::List(_)) => {
            unlike::annotated(engine, *t, v)
        }
        PropTy::ListOf(_) | PropTy::Native(Ty::List(_)) => to(engine, ty, v).unwrap_or_else(|v| {
            let Value::Js(r) = &v else { return Value::Array(Rc::default()) };
            let all = if engine.js().shape(r) == Shape::Array { engine.js().elements(r) } else { Default::default() };
            let one = |v: &Value| to(engine, &member(ty), v.clone()).unwrap_or(Value::Null);
            Value::from(all.iter().map(one).collect::<Vec<_>>())
        }),
        _ => to(engine, ty, v).unwrap_or(Value::Null),
    }
}

/// What a list of objects has.
fn member(ty: &PropTy) -> PropTy {
    match ty {
        PropTy::ListOf(of) => PropTy::Object(*of),
        PropTy::Native(Ty::List(of)) => PropTy::Native(Ty::Object(of)),
        _ => *ty,
    }
}

/// Gives the value back when it doesn't fit.
pub fn to(engine: &Engine, ty: &PropTy, v: Value) -> Result<Value, Value> {
    // An attached type used as an object, e.g. Connections { target: item.Keys },
    // denotes that item's attached object. Keep the type wrapper for var and enums.
    let v = if matches!(ty, PropTy::Object(_) | PropTy::Native(Ty::Object(_)))
        && let Value::Type(t) = &v
        && let crate::value::TypeValue::Type { ty, on } = &**t
        && let Some(class) = ty.class.attached
    {
        Value::object(on.upgrade().filter(|o| !o.is_ending()).map(|o| o.attached(class)))
    } else {
        v
    };
    let ty = match ty {
        PropTy::Native(t) => *t,
        PropTy::Object(want) => {
            return match &v {
                Value::Null => Ok(v),
                Value::Object(o) if o.is_destroyed() => Ok(Value::Null),
                Value::Object(o) if Type::accepts(*want, o.ty()) => Ok(v),
                _ => Err(v),
            };
        }
        // Only reached for a list without its own storage.
        PropTy::ListOf(_) => return Err(v),
        PropTy::QmlEnum => Ty::Int,
    };
    // JavaScript values that hold a native one were unwrapped on their way in; what is left converts by content.
    let v = match (v, ty) {
        (Value::Js(js), Ty::Seq(_)) => match engine.js().shape(&js) {
            Shape::Array => Value::Array(engine.js().elements(&js)),
            _ => Value::Js(js),
        },
        (Value::Js(js), Ty::Array | Ty::Date | Ty::Easing) => match engine.js().unpack(&js, ty) {
            Some(v) => v,
            None => return Err(Value::Js(js)),
        },
        (Value::Js(js), Ty::Url | Ty::String) if engine.js().shape(&js) == Shape::Url => {
            let url = Value::Url(engine.js().text(&Value::Js(js)));
            if ty == Ty::Url { url } else { Value::String(url.text()) }
        }
        (v, _) => v,
    };
    let string = if let Value::String(s) | Value::Url(s) = &v { Some(s.clone()) } else { None };
    Ok(match (ty, &v) {
        // A C++ `var` keeps whole numbers as such, and these have one zero.
        (Ty::Var, Value::Number(n)) => Value::Number(n + 0.),
        (Ty::Var, _) => v,
        (_, Value::Undefined) => return Err(v),

        (Ty::Bool, Value::Url(_)) => return Err(v),
        (Ty::Bool, Value::Js(_)) if engine.js().is_function(&v) => return Err(v),
        (Ty::Bool, _) => Value::Bool(v.truthy()),
        (Ty::Int, Value::Number(n)) => Value::Number(f64::from(to_int32(*n))),
        (Ty::Int, Value::Bool(b)) => Value::from(i32::from(*b)),
        (Ty::Int, Value::String(s)) => {
            let Some(n) = c_number(s) else { return Err(v) };
            Value::Number(f64::from(n.round() as i32))
        }
        (Ty::Real, Value::Number(_)) => v,
        (Ty::Real, Value::Null | Value::Bool(_) | Value::String(_)) => Value::Number(v.number()),
        (Ty::Enum(_), Value::Number(_) | Value::Bool(_)) => Value::Number(f64::from(to_int32(v.number()))),

        (Ty::String, Value::String(_)) => v,
        (Ty::String, Value::Null) => Value::str(""),
        (Ty::String, Value::Number(n)) => Value::from(unlike::number_text(*n)),
        (Ty::String, Value::Bool(_) | Value::Url(_) | Value::Color(_)) => Value::String(v.text()),
        (Ty::Url, Value::Url(_)) => v,
        (Ty::Url, Value::String(s)) => Value::Url(s.clone()),

        (Ty::Color, Value::Color(_)) => v,
        (Ty::Color, Value::String(s)) => Value::Color(crate::color::parse(s).unwrap_or_default()),
        (Ty::Color, Value::Number(_) | Value::Bool(_) | Value::Null) => Value::Color(dux_scene::Color::BLACK),

        (Ty::Point, Value::Point(_))
        | (Ty::Size, Value::Size(_))
        | (Ty::IntPoint, Value::IntPoint(_))
        | (Ty::IntSize, Value::IntSize(_))
        | (Ty::Rect, Value::Rect(_))
        | (Ty::Vec2, Value::Vec2(_))
        | (Ty::Vec3, Value::Vec3(_))
        | (Ty::Vec4, Value::Vec4(_))
        | (Ty::Quat, Value::Quat(_))
        | (Ty::Matrix, Value::Matrix(_))
        | (Ty::Font, Value::Font(_))
        | (Ty::Date, Value::Date(_))
        | (Ty::Easing, Value::Easing(_))
        | (Ty::Edge, Value::Edge(..))
        | (Ty::Array, Value::Array(_)) => v,
        (Ty::Point, Value::IntPoint(p)) => Value::Point(*p),
        (Ty::Size, Value::IntSize(s)) => Value::Size(*s),
        (Ty::IntPoint, Value::Point(p)) => Value::IntPoint(Point::new(told(engine, p.x, "x"), told(engine, p.y, "y"))),
        (Ty::IntSize, Value::Size(s)) => {
            Value::IntSize(Size::new(told(engine, s.w, "width"), told(engine, s.h, "height")))
        }
        (Ty::Vec4, Value::Color(c)) => Value::Vec4([c.r, c.g, c.b, c.a]),
        (Ty::Easing, Value::Number(n)) => {
            Value::Easing(Rc::new(crate::value::Easing { kind: *n as u32, ..Default::default() }))
        }
        (
            Ty::Point
            | Ty::Size
            | Ty::IntPoint
            | Ty::IntSize
            | Ty::Rect
            | Ty::Vec2
            | Ty::Vec3
            | Ty::Vec4
            | Ty::Matrix
            | Ty::Quat
            | Ty::Font
            | Ty::Date,
            Value::String(_),
        ) => match string.and_then(|s| literal(ty, &s)) {
            Some(v) => v,
            None => return unlike::write(engine, ty, v),
        },

        (Ty::Seq(of), Value::Array(a)) => {
            // One that is right already stays the same.
            if a.iter().all(|v| is_already(*of, v)) {
                return Ok(v);
            }
            Value::from(unlike::elements(engine, *of, a))
        }
        (Ty::Seq(Ty::Var), Value::List(l)) => {
            let items: Vec<_> = l.to_vec().into_iter().map(Value::Object).collect();
            Value::from(items)
        }
        (Ty::Seq(of), _) => Value::from(unlike::sequence(engine, *of, v)?),
        (Ty::Array, Value::List(l)) => Value::from(l.to_vec().into_iter().map(Value::Object).collect::<Vec<_>>()),
        (Ty::Array, Value::Null) => Value::Array(Rc::default()),
        (Ty::Array, _) => Value::from(vec![v]),

        (Ty::Object(_) | Ty::Component | Ty::Group(_), Value::Null) => v,
        (Ty::Object(_) | Ty::Component, Value::Object(o)) if o.is_destroyed() => Value::Null,
        (Ty::Object(name), Value::Object(o)) if name.is_empty() || o.ty().class.is_named(name) => v,
        (Ty::Group(class), Value::Object(o)) if o.is_class(class) => v,
        (Ty::Component, Value::Object(o)) if o.is_class(&builtin::COMPONENT) => v,
        _ => return unlike::write(engine, ty, v),
    })
}

fn is_already(of: Ty, v: &Value) -> bool {
    match (of, v) {
        (Ty::Int, Value::Number(n)) => f64::from(to_int32(*n)) == *n,
        (Ty::Real, Value::Number(_))
        | (Ty::Bool, Value::Bool(_))
        | (Ty::String, Value::String(_))
        | (Ty::Url, Value::Url(_))
        | (Ty::Color, Value::Color(_))
        | (Ty::Date, Value::Date(_))
        | (Ty::Var, _) => true,
        _ => false,
    }
}

/// A value type written as text.
pub fn literal(ty: Ty, s: &str) -> Option<Value> {
    let f = |v: &[f64], i: usize| v[i] as f32;
    Some(match ty {
        Ty::Color => Value::Color(crate::color::parse(s)?),
        Ty::Point => {
            let n = parse_numbers(s, &[','])?;
            Value::Point(Point::new(n[0], n[1]))
        }
        Ty::Size => {
            let n = parse_numbers(s, &['x'])?;
            Value::Size(Size::new(n[0], n[1]))
        }
        Ty::IntPoint => {
            let n = parse_numbers(s, &[','])?;
            Value::IntPoint(Point::new(whole(n[0]), whole(n[1])))
        }
        Ty::IntSize => {
            let n = parse_numbers(s, &['x'])?;
            Value::IntSize(Size::new(whole(n[0]), whole(n[1])))
        }
        Ty::Rect => {
            let n = parse_numbers(s, &[',', ',', 'x'])?;
            Value::rect(Rect::new(n[0], n[1], n[2], n[3]))
        }
        Ty::Vec2 => {
            let n = parse_numbers(s, &[','])?;
            Value::Vec2([f(&n, 0), f(&n, 1)])
        }
        Ty::Vec3 => {
            let n = parse_numbers(s, &[',', ','])?;
            Value::Vec3([f(&n, 0), f(&n, 1), f(&n, 2)])
        }
        Ty::Vec4 => {
            let n = parse_numbers(s, &[',', ',', ','])?;
            Value::Vec4([f(&n, 0), f(&n, 1), f(&n, 2), f(&n, 3)])
        }
        Ty::Quat => {
            Value::Quat(parse_numbers(s, &[','; 3])?.into_iter().map(|n| n as f32).collect::<Vec<_>>().try_into().ok()?)
        }
        Ty::Matrix => Value::Matrix(Rc::new(
            parse_numbers(s, &[','; 15])?.into_iter().map(|n| n as f32).collect::<Vec<_>>().try_into().ok()?,
        )),
        Ty::Font => crate::font_string::parse(s)?,
        Ty::Date => Value::Date(crate::date::parse(s)?),
        Ty::Url => Value::Url(Rc::from(s)),
        Ty::String => Value::str(s),
        _ => return None,
    })
}

/// Rounded to an `int`, away from zero from the middle.
pub fn whole(n: f64) -> f64 {
    f64::from(n.round() as i64 as i32)
}

/// The number that a text is in C++, which knows fewer forms than JavaScript.
fn c_number(s: &str) -> Option<f64> {
    let s = s.trim();
    let sign = if s.starts_with('-') { -1. } else { 1. };
    match s.trim_start_matches(['+', '-']) {
        "inf" => Some(f64::INFINITY * sign),
        "nan" | "NaN" => Some(f64::NAN),
        t if t.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) => {
            s.parse().ok().filter(|n: &f64| n.is_finite())
        }
        _ => None,
    }
}

/// The same for a member of a whole value. Qt speaks up when that is no number.
fn told(engine: &Engine, n: f64, member: &str) -> f64 {
    if n.is_nan() {
        engine
            .warn(&crate::Error::new(format!("Could not convert QVariant(double, nan) to int for property {member}")));
    }
    whole(n)
}

#[inline]
pub fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).cloned().unwrap_or_default()
}

#[inline]
pub fn number(a: &[Value], i: usize) -> f64 {
    a.get(i).map_or(0., Value::number)
}

pub fn values(o: &Obj, v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.as_ref().clone(),
        Value::List(l) => l.to_vec().into_iter().map(Value::from).collect(),
        Value::Js(r) if o.engine().js().is_array(r) => o.engine().js().entries(r).into_iter().map(|(_, v)| v).collect(),
        _ => vec![],
    }
}

/// The objects a list property takes from a value. `None` when it isn't written at all. `nulls`: whether anything else
/// has its place there too, as a null.
pub fn objects(engine: &Engine, v: &Value, nulls: bool) -> Option<Items> {
    let other = || nulls.then(|| Obj::nothing(engine));
    Some(match v {
        Value::Undefined => return None,
        Value::Object(o) => std::iter::once(o.clone()).collect(),
        // A null in one is an object that has ended.
        Value::List(l) if nulls => l.to_vec().into(),
        Value::List(l) => l.to_vec().into_iter().filter(|o| !o.is_destroyed()).collect(),
        Value::Array(a) => {
            a.iter().filter_map(|v| if let Value::Object(o) = v { Some(o.clone()) } else { other() }).collect()
        }
        Value::Js(js) => return engine.js().objects_in(js, other),
        _ => other().into_iter().collect(),
    })
}

/// Why a property doesn't take `v`. Bindings word it differently from code.
pub fn refusal(engine: &Engine, owner: &Type, slot: Slot, v: &Value, bound: bool) -> String {
    let info = &owner.props[slot];
    if let PropTy::Native(ty) = info.ty {
        unlike::tell_unbuilt(engine, ty, v);
    }
    if bound && engine.js().is_function(v) {
        return "Unable to assign a function to a property of any type other than var.".into();
    }
    let of_object = bound && matches!(v, Value::Object(_));
    let to = match info.ty {
        PropTy::Native(Ty::Int | Ty::Enum(_)) => enumeration(owner.class, info, None).unwrap_or("int").to_owned(),
        PropTy::Object(ObjTy::Qml(Origin { inline: Some(name), .. })) if of_object => name.to_string(),
        PropTy::Native(_) | PropTy::Object(ObjTy::Class(_)) if of_object => {
            type_name(engine, &info.ty).trim_end_matches('*').to_owned()
        }
        _ => type_name(engine, &info.ty),
    };
    format!("{} assign {} to {to}", if bound { "Unable to" } else { "Cannot" }, describe(engine, v, bound))
}

/// The C++ name of the enum of a native property, or of a field of the value in it: `QQuickImage::FillMode`.
pub(crate) fn enumeration(class: &Class, property: &PropInfo, field: Option<Atom>) -> Option<&'static str> {
    match field {
        // A document can declare a property by the name of a native one.
        _ if matches!(property.default, Def::Declared) => None,
        // Most literals are these.
        None if matches!(property.ty, PropTy::Native(Ty::Real | Ty::Bool | Ty::String | Ty::Color | Ty::Url)) => None,
        None => enum_name(class, property.name.str()),
        Some(known::TYPE) => Some("QEasingCurve::Type"),
        Some(known::CAPITALIZATION) => Some("QFont::Capitalization"),
        Some(known::HINTING) => Some("QFont::HintingPreference"),
        Some(_) => None,
    }
}

/// What the text of a literal stands for in an enum, or in flags. `own` knows the enums of the property's class.
pub(crate) fn enum_literal(of: &str, text: &str, own: impl Fn(&str) -> Option<i32>) -> Option<Value> {
    let place = |names: &[&str], name: &str| names.iter().position(|n| *n == name).map(|i| i as i32);
    let qt = |name: &str| builtin::QT.enums.iter().flat_map(|e| e.values).find(|(n, _)| *n == name).map(|(_, v)| *v);
    let one = |name: &str| match of {
        "QEasingCurve::Type" => place(crate::font_string::EASINGS, name),
        "QFont::Capitalization" => {
            place(&["MixedCase", "AllUppercase", "AllLowercase", "SmallCaps", "Capitalize"], name)
        }
        "QFont::HintingPreference" => {
            place(&["PreferDefaultHinting", "PreferNoHinting", "PreferVerticalHinting", "PreferFullHinting"], name)
        }
        _ if of.contains("Qt::") => own(name).or_else(|| qt(name)).or_else(|| crate::qt_enums::value(name)),
        _ => own(name),
    };
    if !of.starts_with("QFlags<") {
        return one(text).map(Value::from);
    }
    text.split('|').try_fold(0, |all, name| Some(all | one(name.trim())?)).map(Value::from)
}

/// The class, the property and the enum in each line, sorted by bytes, as the type descriptions of Qt and Quickshell
/// have them.
static ENUM_NAMES: &str = include_str!("enum_names.in");

fn enum_name(class: &Class, property: &str) -> Option<&'static str> {
    let mut key = String::new();
    class.chain().find_map(|c| {
        key.clear();
        key.extend([&*c.qt_name(), " ", property, " "]);
        let (mut from, mut to) = (0, ENUM_NAMES.len());
        while from < to {
            let start = ENUM_NAMES[from..(from + to) / 2].rfind('\n').map_or(from, |i| from + i + 1);
            let end = ENUM_NAMES[start..to].find('\n').map_or(to, |i| start + i);
            let line = &ENUM_NAMES[start..end];
            match line.strip_prefix(&*key) {
                Some(name) => return Some(name),
                None if *line < *key => from = end + 1,
                None => to = start,
            }
        }
        None
    })
}

/// The value's type as Qt's messages name it: a binding tells an object's class.
pub fn describe(engine: &Engine, v: &Value, bound: bool) -> String {
    let ty = match v {
        Value::Live(b) => match b.list_of() {
            Some((of, _)) => return type_name(engine, &PropTy::Native(crate::link::seq(of))),
            None => return describe(engine, &b.now(), bound),
        },
        Value::Undefined => return "[undefined]".into(),
        Value::Null => return if bound { "null" } else { "std::nullptr_t" }.into(),
        Value::Bool(_) => Ty::Bool,
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 2_147_483_648.0 => Ty::Int,
        Value::Number(_) => Ty::Real,
        Value::Object(o) if bound => return o.ty().printed(engine).to_string(),
        Value::Object(_) => return "QObject*".into(),
        Value::Type(_) => return "QJSValue".into(),
        Value::Js(r) => match engine.js().shape(r) {
            Shape::Date => Ty::Date,
            Shape::RegExp => return "QRegularExpression".into(),
            Shape::Function => return "JavaScript function".into(),
            Shape::Object | Shape::Array | Shape::Url => return "QJSValue".into(),
        },
        Value::List(_) => return "QQmlListReference".into(),
        // Typed lists mostly, whose type went when the value was taken.
        Value::Array(a) => match &***a {
            [Value::String(_), ..] if a.iter().all(|v| matches!(v, Value::String(_))) => Ty::Seq(&Ty::String),
            [Value::Number(_), ..] if a.iter().all(|v| matches!(v, Value::Number(n) if n.fract() == 0.)) => {
                Ty::Seq(&Ty::Int)
            }
            [Value::Number(_), ..] if a.iter().all(|v| matches!(v, Value::Number(_))) => Ty::Seq(&Ty::Real),
            [Value::Bool(_), ..] if a.iter().all(|v| matches!(v, Value::Bool(_))) => Ty::Seq(&Ty::Bool),
            _ => Ty::Array,
        },
        Value::String(_) => Ty::String,
        Value::Url(_) => Ty::Url,
        Value::Color(_) => Ty::Color,
        Value::Point(_) => Ty::Point,
        Value::Size(_) => Ty::Size,
        Value::IntPoint(_) => Ty::IntPoint,
        Value::IntSize(_) => Ty::IntSize,
        Value::Rect(_) => Ty::Rect,
        Value::Vec2(_) => Ty::Vec2,
        Value::Vec3(_) => Ty::Vec3,
        Value::Vec4(_) => Ty::Vec4,
        Value::Quat(_) => Ty::Quat,
        Value::Matrix(_) => Ty::Matrix,
        Value::Font(_) => Ty::Font,
        Value::Date(_) => Ty::Date,
        Value::Easing(_) => Ty::Easing,
        Value::Edge(..) => Ty::Edge,
    };
    qt_name(engine, ty).into_owned()
}

/// The C++ class of the type that goes by `name` in QML.
fn class_name(engine: &Engine, name: &'static str) -> Cow<'static, str> {
    match engine.class_named(name) {
        Some(c) if !name.is_empty() => c.qt_name(),
        _ => qt_class(name),
    }
}

fn qt_name(engine: &Engine, ty: Ty) -> Cow<'static, str> {
    Cow::Borrowed(match ty {
        Ty::Var => "QVariant",
        Ty::Bool => "bool",
        Ty::Int | Ty::Enum(_) => "int",
        Ty::Real => "double",
        Ty::String => "QString",
        Ty::Url => "QUrl",
        Ty::Color => "QColor",
        Ty::Point => "QPointF",
        Ty::Size => "QSizeF",
        Ty::IntPoint => "QPoint",
        Ty::IntSize => "QSize",
        Ty::Rect => "QRectF",
        Ty::Vec2 => "QVector2D",
        Ty::Vec3 => "QVector3D",
        Ty::Vec4 => "QVector4D",
        Ty::Quat => "QQuaternion",
        Ty::Matrix => "QMatrix4x4",
        Ty::Font => "QFont",
        Ty::Date => "QDateTime",
        Ty::Easing => "QEasingCurve",
        Ty::Edge => "QQuickAnchorLine",
        Ty::Object(n) => return class_name(engine, n),
        Ty::Group(c) => return c.qt_name(),
        Ty::Component => "QQmlComponent",
        Ty::List(n) => return format!("QQmlListProperty<{}>", class_name(engine, n)).into(),
        Ty::Seq(Ty::String) => "QStringList",
        Ty::Seq(Ty::Var) | Ty::Array => "QVariantList",
        Ty::Seq(t) => return format!("QList<{}>", qt_name(engine, *t)).into(),
    })
}

pub fn type_name(engine: &Engine, ty: &PropTy) -> String {
    match ty {
        PropTy::Native(t @ (Ty::Object(_) | Ty::Group(_) | Ty::Component)) => format!("{}*", qt_name(engine, *t)),
        PropTy::Native(t) => qt_name(engine, *t).into_owned(),
        PropTy::Object(ObjTy::Class(c)) => format!("{}*", c.qt_name()),
        PropTy::ListOf(ObjTy::Class(c)) => format!("QQmlListProperty<{}>", c.qt_name()),
        PropTy::Object(ObjTy::Qml(o)) => match o.inline {
            // Qt numbers them in an order of its own.
            Some(name) => format!("ANON_QML_IC_{name}_0*"),
            None => {
                let made = engine.qml_type(*o).map(|t| t.printed(engine).to_string()).unwrap_or_default();
                if made.contains("_QMLTYPE_") {
                    return made + "*";
                }
                let url = o.url.str();
                let file = crate::link::without_query(url).rsplit('/').next().unwrap_or("").trim_end_matches(".qml");
                format!("{file}_QMLTYPE_{}*", engine.next_type())
            }
        },
        PropTy::ListOf(ObjTy::Qml(_)) => format!("QQmlListProperty<{}>", item_name(engine, ty)),
        PropTy::QmlEnum => "int".into(),
    }
}

/// What a field of a value type holds.
pub(crate) fn field_name(of: &Value, field: Atom) -> String {
    match crate::valuetype::field_type(of, field) {
        Some(_) if matches!(of, Value::Easing(_)) && field == known::TYPE => "QQmlEasing::Type".into(),
        Some(ty) => ty.name().into(),
        None => format!("\"{field}\""),
    }
}

/// What a list holds.
pub(crate) fn item_name(engine: &Engine, list: &PropTy) -> String {
    match list {
        PropTy::Native(Ty::List(n)) => class_name(engine, n).into_owned(),
        PropTy::ListOf(ObjTy::Class(c)) => c.qt_name().into_owned(),
        PropTy::ListOf(of) => type_name(engine, &PropTy::Object(*of)).trim_end_matches('*').to_owned(),
        _ => String::new(),
    }
}

/// How messages at load time name what a literal should have been.
pub fn expected(ty: &PropTy) -> &'static str {
    match ty {
        PropTy::Native(t) => match t {
            Ty::Bool => "boolean",
            Ty::Int => "int",
            Ty::Real => "number",
            Ty::String => "string",
            Ty::Url => "url",
            Ty::Color => "color",
            Ty::Point | Ty::IntPoint => "point",
            Ty::Size | Ty::IntSize => "size",
            // As Qt calls it.
            Ty::Rect => "point",
            Ty::Vec2 => "2D vector",
            Ty::Vec3 => "3D vector",
            Ty::Vec4 => "4D vector",
            Ty::Quat => "quaternion",
            Ty::Date => "datetime",
            Ty::Array | Ty::Seq(_) => "array",
            _ => "object",
        },
        PropTy::QmlEnum => "int",
        PropTy::Object(_) | PropTy::ListOf(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_enum_is_found_by_its_property() {
        assert!(ENUM_NAMES.lines().is_sorted());
        let component = &builtin::COMPONENT;
        let mut parts = ENUM_NAMES.lines().map(|l| l.splitn(3, ' ').collect::<Vec<_>>());
        assert!(parts.all(|p| p.len() == 3));
        assert_eq!(enum_name(component, "status"), Some("QQmlComponent::Status"));
        assert_eq!(enum_name(component, "nothing"), None);
    }
}
