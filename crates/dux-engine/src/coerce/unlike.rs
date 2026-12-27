//! What a value becomes for a property of another kind, as recorded from Qt. Three rules differ: a write or a binding
//! converts as C++ does, the parameters of functions and the elements of an array as JavaScript, and a single value
//! for a list has rules of its own.

use super::{describe, qt_name, to, to_int32, whole};
use crate::Error;
use crate::engine::Engine;
use crate::js::Shape;
use crate::types::{Def, PropTy, Ty, initial};
use crate::value::{Value, string_to_number};
use crate::valuetype;

/// Qt's class behind a value type that is built from the members of any object.
fn built(ty: Ty) -> Option<&'static str> {
    Some(match ty {
        Ty::Color => "QQuickColorValueType",
        Ty::Point => "QQmlPointFValueType",
        Ty::Size => "QQmlSizeFValueType",
        Ty::IntPoint => "QQmlPointValueType",
        Ty::IntSize => "QQmlSizeValueType",
        Ty::Rect => "QQmlRectFValueType",
        Ty::Vec2 => "QQuickVector2DValueType",
        Ty::Vec3 => "QQuickVector3DValueType",
        Ty::Vec4 => "QQuickVector4DValueType",
        Ty::Quat => "QQuickQuaternionValueType",
        Ty::Matrix => "QQuickMatrix4x4ValueType",
        Ty::Font => "QQuickFontValueType",
        _ => return None,
    })
}

/// Qt could not make a value type's object from what `from` tells.
pub(crate) fn not_built(engine: &Engine, ty: Ty, from: &str) {
    let Some(class) = built(ty) else { return };
    engine
        .warn(&Error::new(format!("Could not find any constructor for value type {class} to call with value {from}")));
}

fn blank(ty: Ty) -> Value {
    initial(&PropTy::Native(ty), Def::Zero)
}

fn shape(engine: &Engine, v: &Value) -> Option<Shape> {
    if let Value::Js(r) = v { Some(engine.js().shape(r)) } else { None }
}

/// The members of the same names that `v` has, the others as they are by default.
fn from_members(engine: &Engine, ty: Ty, v: &Value) -> Value {
    let mut made = blank(ty);
    if matches!(ty, Ty::Color | Ty::Matrix) {
        return made;
    }
    if let Value::Js(r) = v {
        return engine.js().assembled(r, made);
    }
    for &f in valuetype::fields(&made) {
        let member = match v {
            Value::Object(o) if !o.is_destroyed() => o.ty().slot(f).map(|s| o.get(s)),
            v => valuetype::get(v, f),
        };
        // An item's anchor lines have the names of a rectangle's sides.
        if let Some(member) = member.filter(|m| !matches!(m, Value::Undefined | Value::Edge(..)))
            && let Some(new) = valuetype::set(&made, f, &member)
        {
            made = new;
        }
    }
    made
}

/// A string, date, address, regular expression or list has no members to look for, nor has a function or a scalar.
fn has_members(engine: &Engine, v: &Value) -> bool {
    match v {
        Value::Js(_) => matches!(shape(engine, v), Some(Shape::Object | Shape::Array)),
        Value::Undefined
        | Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Url(_)
        | Value::Date(_)
        | Value::Array(_)
        | Value::List(_) => false,
        _ => true,
    }
}

/// The write of a value that isn't of the type and has no conversion of its own.
pub(super) fn write(engine: &Engine, ty: Ty, v: Value) -> Result<Value, Value> {
    let shape = shape(engine, &v);
    if shape == Some(Shape::Function) || matches!(v, Value::Undefined) {
        return Err(v);
    }
    Ok(match ty {
        Ty::Real if !matches!(v, Value::Url(_)) => Value::Number(engine.js().number(&v)),
        Ty::String => match (&v, shape) {
            (Value::Js(_), Some(Shape::Date)) | (Value::Date(_), _) => Value::String(engine.js().text(&v)),
            (Value::Js(r), Some(Shape::Array)) => joined(engine, &engine.js().elements(r)),
            (Value::Array(a), _) => joined(engine, a),
            (Value::Font(_), _) => Value::from(v.text().trim_start_matches("QFont(").trim_end_matches(')')),
            _ => return Err(v),
        },
        Ty::Color if !matches!(shape, Some(Shape::RegExp)) && !matches!(v, Value::Array(_) | Value::List(_)) => {
            blank(ty)
        }
        Ty::Color => return Err(v),
        _ if built(ty).is_some() => match &v {
            Value::Null => blank(ty),
            Value::String(_) if matches!(ty, Ty::Vec2 | Ty::Vec3 | Ty::Vec4 | Ty::Quat | Ty::Matrix) => blank(ty),
            v if has_members(engine, v) => from_members(engine, ty, v),
            _ => return Err(v),
        },
        _ => return Err(v),
    })
}

/// The text of an array has a character for each element: the first one of a string, else the one of its number.
fn joined(engine: &Engine, all: &[Value]) -> Value {
    let unit = |v: &Value| match v {
        Value::String(s) => s.encode_utf16().next().unwrap_or_default(),
        v => to_int32(engine.js().number(v)) as u16,
    };
    Value::from(String::from_utf16_lossy(&all.iter().map(unit).collect::<Vec<_>>()))
}

/// Qt tells of value types that it could not build before it tells that the value doesn't fit.
pub(super) fn tell_unbuilt(engine: &Engine, ty: Ty, v: &Value) {
    let shape = shape(engine, v);
    if matches!(v, Value::Undefined | Value::Null | Value::String(_)) || shape == Some(Shape::Function) {
        return;
    }
    if built(ty).is_some() {
        not_built(engine, ty, &variant(engine, v));
    }
}

/// A value as Qt's debug output prints its `QVariant`.
fn variant(engine: &Engine, v: &Value) -> String {
    let date = |ms: f64| match crate::civil::iso(ms) {
        Some((date, zone)) => format!("QDateTime({} {zone} Qt::LocalTime)", date.replacen('T', " ", 1)),
        None => "QDateTime(Invalid)".into(),
    };
    let shown = match v {
        Value::Undefined => return "QVariant(Invalid)".into(),
        Value::Number(n) => number_text(*n),
        Value::Url(_) => format!("QUrl({})", v.text()),
        Value::Date(ms) => date(*ms),
        Value::Js(r) => match engine.js().shape(r) {
            Shape::Date => date(engine.js().date(r).unwrap_or(f64::NAN)),
            Shape::RegExp => {
                format!("QRegularExpression({}, QRegularExpression::PatternOptions(NoPatternOption))", {
                    engine.js().get(r, "source")
                })
            }
            _ => String::new(),
        },
        v => member_text(v),
    };
    format!("QVariant({}, {shown})", describe(engine, v, false))
}

fn member_text(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("QList({})", a.iter().map(member_text).collect::<Vec<_>>().join(", ")),
        Value::List(_) => String::new(),
        Value::Number(n) => number_text(*n),
        v => v.text().to_string(),
    }
}

/// A number as C++ prints it: as briefly as it goes. Whole ones that an `int` holds keep their digits.
pub(super) fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "nan".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "inf" } else { "-inf" }.into();
    }
    if n.fract() == 0.0 && n.abs() < 2_147_483_648.0 {
        return format!("{}", n as i64);
    }
    let (digits, power) = psychoscript::shortest_digits(n.abs());
    let sign = if n < 0.0 { "-" } else { "" };
    let (first, rest) = digits.split_at(1);
    let point = if rest.is_empty() { "" } else { "." };
    let brief = format!("{sign}{first}{point}{rest}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    // Longer than any brief form.
    if n.abs() < 1e-30 || n.abs() > 1e30 {
        return brief;
    }
    let whole = (power + 1).max(0) as usize;
    let plain = match digits.split_at_checked(whole) {
        Some(("", all)) => format!("{sign}0.{}{all}", "0".repeat((-1 - power) as usize)),
        Some((all, "")) => format!("{sign}{all}"),
        Some((before, after)) => format!("{sign}{before}.{after}"),
        None => format!("{sign}{digits}{}", "0".repeat(whole - digits.len())),
    };
    if brief.len() < plain.len() { brief } else { plain }
}

/// A single value for a list. Text gives its characters.
pub(super) fn sequence(engine: &Engine, of: Ty, v: Value) -> Result<Vec<Value>, Value> {
    if matches!(v, Value::Undefined) || shape(engine, &v) == Some(Shape::Function) {
        return Err(v);
    }
    Ok(match (of, &v) {
        (Ty::Url, Value::String(_) | Value::Url(_)) => vec![to(engine, &PropTy::Native(of), v)?],
        (Ty::Url, _) => Vec::new(),
        (_, Value::String(s)) => s
            .encode_utf16()
            .map(|c| match of {
                Ty::Int | Ty::Enum(_) => Value::from(i32::from(c)),
                Ty::Bool => Value::Bool(true),
                Ty::String | Ty::Var => Value::from(String::from_utf16_lossy(&[c])),
                _ => blank(of),
            })
            .collect(),
        (Ty::Var, _) => vec![v],
        (Ty::String, _) => vec![text_of_one(engine, &v).unwrap_or_else(|| blank(of))],
        _ => vec![pushed_scalar(engine, of, &v)],
    })
}

fn text_of_one(engine: &Engine, v: &Value) -> Option<Value> {
    let date = |ms: f64| crate::civil::iso(ms).map(|(date, _)| Value::from(date));
    match v {
        Value::Bool(_) | Value::Number(_) | Value::Color(_) | Value::Url(_) | Value::Font(_) => {
            to(engine, &PropTy::Native(Ty::String), v.clone()).ok()
        }
        Value::Date(ms) => date(*ms),
        Value::Js(r) => date(engine.js().date(r)?),
        _ => None,
    }
}

/// As a `QVariant` converts, with the default for what doesn't.
fn pushed_scalar(engine: &Engine, of: Ty, v: &Value) -> Value {
    match (of, v) {
        (Ty::Int | Ty::Enum(_), Value::Number(n)) => Value::Number(whole(*n)),
        (Ty::Int | Ty::Real | Ty::Bool, Value::Number(_) | Value::Bool(_)) => {
            to(engine, &PropTy::Native(of), v.clone()).unwrap_or_else(|_| blank(of))
        }
        (Ty::Color, Value::Color(_))
        | (Ty::Date, Value::Date(_))
        | (Ty::Point, Value::Point(_))
        | (Ty::Size, Value::Size(_))
        | (Ty::Rect, Value::Rect(_))
        | (Ty::Font, Value::Font(_)) => v.clone(),
        (Ty::Date, Value::Js(r)) => engine.js().date(r).map_or_else(|| blank(of), Value::Date),
        _ => blank(of),
    }
}

/// An element that code adds to a list, or puts in the place of another.
pub fn pushed(engine: &Engine, of: Ty, v: Value) -> Value {
    match (of, &v) {
        (Ty::Var, _) => v,
        (Ty::Int | Ty::Enum(_), Value::String(s)) => s.trim().parse::<i32>().map_or_else(|_| blank(of), Value::from),
        (Ty::Int | Ty::Enum(_), _) => pushed_scalar(engine, of, &v),
        (Ty::Real, Value::Undefined) => Value::Number(f64::NAN),
        (Ty::Real, v) if shape(engine, v) == Some(Shape::Function) => Value::Number(f64::NAN),
        (Ty::Bool, _) => Value::Bool(v.truthy() && !matches!(v, Value::Url(_))),
        (Ty::String, Value::Js(_)) if shape(engine, &v) == Some(Shape::Array) => {
            to(engine, &PropTy::Native(of), v).unwrap_or_else(|_| blank(of))
        }
        // The members of an object or of another value type aren't looked at here.
        (_, v) if built(of).is_some() && has_members(engine, v) && !matches!(v, Value::Js(_)) => {
            pushed_scalar(engine, of, v)
        }
        _ => to(engine, &PropTy::Native(of), v).unwrap_or_else(|_| blank(of)),
    }
}

/// The elements of an array for a list of values.
pub(super) fn elements(engine: &Engine, of: Ty, all: &[Value]) -> Vec<Value> {
    let element = |(i, v): (usize, &Value)| {
        let is_same = match (of, v) {
            (Ty::Int | Ty::Real | Ty::Bool | Ty::String | Ty::Var, _) => true,
            _ if built(of).is_some() => match annotated(engine, of, v.clone()) {
                Value::Undefined => false,
                v => return v,
            },
            _ => false,
        };
        if is_same {
            return match annotated(engine, of, v.clone()) {
                Value::Undefined if of != Ty::Var => blank(of),
                v => v,
            };
        }
        match to(engine, &PropTy::Native(of), v.clone()) {
            Ok(v) => v,
            Err(v) => {
                if built(of).is_some() {
                    not_built(engine, of, &variant(engine, &v));
                }
                if !matches!(v, Value::Undefined) {
                    let from = match shape(engine, &v) {
                        Some(Shape::Object) => "QVariantMap".into(),
                        Some(Shape::Array) => "QVariantList".into(),
                        Some(Shape::Function | Shape::Url) => "QJSValue".into(),
                        _ => describe(engine, &v, false),
                    };
                    engine.warn(&Error::new(format!(
                        "Could not convert array value at position {i} from {from} to {}",
                        qt_name(engine, of)
                    )));
                }
                blank(of)
            }
        }
    };
    all.iter().enumerate().map(element).collect()
}

/// A parameter or result of a function whose type is written down.
pub(super) fn annotated(engine: &Engine, ty: Ty, v: Value) -> Value {
    let js = engine.js();
    match (ty, &v) {
        (Ty::Var, _) => v,
        (Ty::Int | Ty::Enum(_), Value::Number(n)) => Value::Number(f64::from(to_int32(*n))),
        (Ty::Int | Ty::Enum(_), Value::String(s)) => Value::Number(f64::from(to_int32(string_to_number(s)))),
        (Ty::Int | Ty::Enum(_), _) => Value::Number(f64::from(to_int32(js.number(&v)))),
        (Ty::Real, Value::Number(_)) => v,
        (Ty::Real, _) => Value::Number(js.number(&v)),
        (Ty::Bool, _) => Value::Bool(v.truthy()),
        (Ty::String, Value::String(_)) => v,
        (Ty::String, _) => Value::String(js.text(&v)),
        (Ty::Url, Value::String(_) | Value::Url(_)) => to(engine, &PropTy::Native(ty), v).unwrap_or_else(|_| blank(ty)),
        (Ty::Url, _) => blank(ty),
        // Unlike a property, a parameter reads no text.
        (Ty::Date, Value::String(_)) => Value::Date(f64::NAN),
        (Ty::Seq(_) | Ty::Array, _) if v.is_nullish() => blank(ty),
        (Ty::Seq(of), Value::Js(r)) => {
            let all = if js.shape(r) == Shape::Array { js.elements(r) } else { Default::default() };
            Value::from(all.iter().map(|v| pushed(engine, *of, v.clone())).collect::<Vec<_>>())
        }
        // The list of a property of another type is not converted, unlike one that code made.
        (Ty::Seq(of), Value::Array(a)) if !a.iter().all(|v| super::is_already(*of, v)) => blank(ty),
        (Ty::Seq(_), Value::Array(_)) => v,
        (Ty::Seq(_), _) => blank(ty),
        _ => match built(ty) {
            Some(_) => match &v {
                // A function, date or regular expression is an object like any other here.
                Value::Js(_) | Value::Url(_) | Value::Date(_) if !has_members(engine, &v) => blank(ty),
                Value::Null | Value::Bool(_) | Value::Number(_) if ty == Ty::Color => blank(ty),
                Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_) => {
                    not_built(engine, ty, &js.text(&v));
                    Value::Undefined
                }
                Value::String(s) if !matches!(ty, Ty::Color | Ty::Font) => {
                    not_built(engine, ty, s);
                    if matches!(ty, Ty::Point | Ty::Size | Ty::Rect | Ty::IntPoint | Ty::IntSize) {
                        return Value::Undefined;
                    }
                    to(engine, &PropTy::Native(ty), v).unwrap_or_else(|_| blank(ty))
                }
                _ => to(engine, &PropTy::Native(ty), v).unwrap_or_else(|_| blank(ty)),
            },
            None => to(engine, &PropTy::Native(ty), v).unwrap_or_else(|_| blank(ty)),
        },
    }
}

/// An argument of a signal, or what it is instead if Qt refuses it.
pub(crate) fn as_argument(engine: &Engine, ty: Ty, v: &Value) -> Result<Value, Value> {
    use Value::{Array, Bool, Date, Js, List, Null, Number, Object, String, Undefined, Url};
    let shape = shape(engine, v);
    let blank = || blank(ty);
    match (ty, v) {
        (Ty::Url, String(_) | Url(_)) | (Ty::Color, Null | Bool(_) | Number(_) | Url(_)) => {}
        (Ty::Url, _) if shape != Some(Shape::Url) => return Err(blank()),
        (_, Undefined | Null | Bool(_) | Number(_) | Url(_)) if built(ty).is_some() => {
            not_built(engine, ty, &engine.js().text(v));
            return Err(blank());
        }
        (Ty::Point | Ty::Size | Ty::Rect | Ty::IntPoint | Ty::IntSize, String(s)) => {
            not_built(engine, ty, s);
            return Err(blank());
        }
        (Ty::Date, String(_)) => return to(engine, &PropTy::Native(ty), v.clone()).map_err(|_| blank()),
        (Ty::Date, _) if !matches!(v, Date(_)) && shape != Some(Shape::Date) => return Err(blank()),
        (Ty::Seq(of), _) => {
            let element = |v: &Value| match annotated(engine, *of, v.clone()) {
                Undefined if *of != Ty::Var => self::blank(*of),
                v => v,
            };
            let all: Vec<_> = match (v, shape) {
                (Array(a), _) if a.iter().all(|v| super::is_already(*of, v)) => return Ok(v.clone()),
                (Array(a), _) => a.iter().map(element).collect(),
                (List(l), _) if *of == Ty::Var => l.to_vec().into_iter().map(Object).collect(),
                (Js(r), Some(Shape::Array)) => engine.js().elements(r).iter().map(element).collect(),
                (String(_), _) if *of == Ty::String => vec![v.clone()],
                (String(s), _) if *of == Ty::Var => s.chars().map(|c| Value::from(c.to_string())).collect(),
                (Js(_), Some(Shape::Object | Shape::Function)) if matches!(of, Ty::String | Ty::Var) => Vec::new(),
                _ => return Err(blank()),
            };
            return Ok(all.into());
        }
        _ => {}
    }
    Ok(match annotated(engine, ty, v.clone()) {
        Undefined if ty != Ty::Var => blank(),
        v => v,
    })
}

#[cfg(test)]
mod tests {
    use super::number_text;

    #[test]
    fn numbers_print_as_briefly_as_they_can() {
        for (n, s) in [
            (100_000.0, "100000"),
            (2_147_483_648.0, "2147483648"),
            (1.7353e12, "1.7353e+12"),
            (1_735_300_000_123.0, "1735300000123"),
            (1e-4, "1e-04"),
            (0.001, "0.001"),
            (-1234.5, "-1234.5"),
            (0.5 + 1.0 / 131_072.0, "0.5000076293945312"),
            (1.5e-7, "1.5e-07"),
            (0.1 + 0.2, "0.30000000000000004"),
            (100_000_000_000.5, "100000000000.5"),
            (-1e12, "-1e+12"),
            (-0.0, "0"),
            (5e-324, "5e-324"),
            (f64::NAN, "nan"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            assert_eq!(number_text(n), s);
        }
    }
}
