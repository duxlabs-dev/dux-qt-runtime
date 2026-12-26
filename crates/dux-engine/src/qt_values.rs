//! The functions of `Qt` that make colours, fonts and matrices, with what Qt says of values that make none.

use std::rc::Rc;

use dux_scene::Color;

use crate::atom::known as k;
use crate::engine::Engine;
use crate::error::Error;
use crate::font_string::part;
use crate::object::Obj;
use crate::value::Value;
use crate::valuetype::{self, Field};
use crate::{Font, Ty, color};

type R = Result<Value, Error>;

fn warn(e: &Engine, text: String) {
    e.warn(&Error::new(text));
}

fn n(a: &[Value], i: usize) -> f32 {
    a.get(i).map_or(1.0, Value::number) as f32
}

/// Red, green and blue, or the same colour by its hue. Values out of range are brought into it.
pub(crate) fn channels(a: &[Value], of: fn(f32, f32, f32, f32) -> Color) -> R {
    Ok(of(n(a, 0), n(a, 1), n(a, 2), n(a, 3)).into())
}

pub(crate) fn hue_channels(a: &[Value], of: fn(f32, f32, f32, f32) -> Color) -> R {
    // `max` also makes NaN 0.
    let at = |i| n(a, i).max(0.0);
    // Greys have no hue at all, -1.
    let hue = if n(a, 0) == -1.0 { -1.0 } else { at(0).min(1.0) };
    let [x, y, alpha] = [1, 2, 3].map(|i| color::channel(at(i)));
    Ok(of(hue, x, y, alpha).into())
}

/// The same for functions and writes that take no value out of range: they give black.
pub fn strict_hue(e: &Engine, what: &str, [h, x, y, a]: [f32; 4]) -> Value {
    let hsl = what.contains("Hsl");
    if (h == -1.0 || (0.0..=1.0).contains(&h)) && [x, y, a].iter().all(|v| (0.0..=1.0).contains(v)) {
        return if hsl { color::from_hsl } else { color::from_hsv }(h, x, y, a).into();
    }
    warn(e, format!("QColor::{what}: {} parameters out of range", if hsl { "HSL" } else { "HSV" }));
    Color::BLACK.into()
}

pub(crate) fn color(_: &Obj, a: &[Value]) -> R {
    let name = a[0].text();
    let c = color::parse(&name);
    c.map(Value::Color).ok_or_else(|| Error::new(format!("\"{name}\" is not a valid color name")))
}

pub(crate) fn color_equal(_: &Obj, a: &[Value]) -> R {
    let one = |v: &Value| match v {
        Value::Color(c) => Ok(*c),
        Value::String(s) => color::parse(s).ok_or_else(|| Error::new("Qt.colorEqual(): Invalid color name")),
        _ => Err(Error::new("Qt.colorEqual(): Invalid arguments")),
    };
    Ok((one(&a[0])? == one(&a[1])?).into())
}

/// A colour's `alpha`, `lighter`, `darker` or `tint`, for the functions of `Qt` and of the colour itself.
pub fn changed(e: &Engine, c: Color, how: &str, by: &[Value]) -> Value {
    let factor = |default| by.first().map_or(default, |v| v.number() as f32);
    let nan = |factor: f32| {
        let is = factor.is_nan();
        if is {
            warn(e, format!("NaN given as argument to color.{how}()"));
        }
        is
    };
    match how {
        "alpha" => {
            let a = factor(1.0);
            tell_alpha(e, a);
            Color { a: color::channel(a), ..c }
        }
        "lighter" if nan(factor(1.5)) => Color::BLACK,
        "lighter" => color::lighter(c, factor(1.5)),
        "darker" if nan(factor(2.0)) => Color::BLACK,
        "darker" => color::darker(c, factor(2.0)),
        _ => match by.first().and_then(Value::as_color) {
            Some(by) => color::tint(c, by),
            None => return Value::Null,
        },
    }
    .into()
}

pub(crate) fn of_color(o: &Obj, a: &[Value], how: &str) -> R {
    Ok(a[0].as_color().map_or(Value::Null, |c| changed(o.engine(), c, how, &a[1..])))
}

fn tell_alpha(e: &Engine, a: f32) {
    if !(0.0..=1.0).contains(&a) {
        warn(e, format!("QColor::setAlphaF: invalid value {}", crate::strings::six_digits(a.into())));
    }
}

/// A value written to a field of a colour or font of a property. `None` leaves it to [`valuetype::set`].
pub(crate) fn write(e: &Engine, to: &Value, f: crate::Atom, x: &Value) -> Option<Value> {
    match to {
        _ if matches!(x, Value::Url(_)) => return None,
        Value::Color(c) => {
            let empty = matches!(x, Value::Array(a) if a.is_empty());
            let v = if empty || x.is_nullish() { 0.0 } else { x.number() as f32 };
            let name = match f {
                k::A => {
                    tell_alpha(e, v);
                    return None;
                }
                k::R => "Red",
                k::G => "Green",
                k::B => "Blue",
                k::HSV_HUE | k::HSV_SATURATION | k::HSV_VALUE => {
                    let (h, s, l) = color::to_hsv(*c);
                    let all = [h, s, l, c.a];
                    return Some(strict_hue(e, "setHsvF", one_of(all, f == k::HSV_HUE, f == k::HSV_SATURATION, v)));
                }
                k::HSL_HUE | k::HSL_SATURATION | k::HSL_LIGHTNESS => {
                    let (h, s, l) = color::to_hsl(*c);
                    let all = [h, s, l, c.a];
                    return Some(strict_hue(e, "setHslF", one_of(all, f == k::HSL_HUE, f == k::HSL_SATURATION, v)));
                }
                _ => return None,
            };
            if v.is_nan() {
                warn(e, format!("QColor::set{name}F: invalid value nan"));
            }
        }
        Value::Font(font) => match f {
            k::POINT_SIZE if x.number() == 0.0 => {
                warn(e, "QFont::setPointSizeF: Point size <= 0 (0.000000), must be greater than 0".into());
            }
            k::POINT_SIZE if font.points.is_none() && font.given & part::SIZE != 0 && x.number() > 0.0 => {
                warn(e, "Both point size and pixel size set. Using pixel size.".into());
                return Some(to.clone());
            }
            k::PIXEL_SIZE if font.points.is_some() && font.given & part::SIZE != 0 && x.number() > 0.0 => {
                warn(e, "Both point size and pixel size set. Using pixel size.".into());
            }
            k::WEIGHT => tell_weight(e, x.number()),
            _ => {}
        },
        _ => {}
    }
    None
}

fn one_of(mut all: [f32; 4], first: bool, second: bool, v: f32) -> [f32; 4] {
    all[if first {
        0
    } else if second {
        1
    } else {
        2
    }] = v;
    all
}

fn tell_weight(e: &Engine, weight: f64) {
    if !weight.is_nan() && !(1.0..=1000.0).contains(&weight) {
        warn(e, format!("QFont::setWeight: Weight must be between 1 and 1000, attempted to set  {weight}"));
    }
}

/// `Qt.font`: of the members of an object the ones that have the right type.
pub(crate) fn font(o: &Obj, a: &[Value]) -> R {
    let (e, invalid) = (o.engine(), || Error::new("Qt.font(): Invalid arguments"));
    let Value::Js(from) = &a[0] else { return Err(invalid()) };
    let mut font = Value::Font(Rc::new(Font { given: 0, ..Font::clone(&valuetype::base_font()) }));
    let mut some = false;
    for f in [
        k::BOLD,
        k::CAPITALIZATION,
        k::FAMILY,
        k::HINTING,
        k::ITALIC,
        k::KERNING,
        k::LETTER_SPACING,
        k::PIXEL_SIZE,
        k::POINT_SIZE,
        k::PREFER_SHAPING,
        k::STRIKEOUT,
        k::STYLE_NAME,
        k::UNDERLINE,
        k::WEIGHT,
        k::WORD_SPACING,
        k::FEATURES,
        k::AXES,
        // Not the typographic line, which Qt leaves out as well.
        k::CONTEXT_MERGING,
    ] {
        let mut x = e.js().get(from, f.str());
        let fits = match (valuetype::field_type(&font, f), &x) {
            (Some(Field::Bool), Value::Bool(_)) | (Some(Field::String), Value::String(_)) => true,
            (Some(Field::Real | Field::Int), Value::Number(_)) => true,
            (Some(Field::List), Value::Js(r)) => {
                x = tags(e, f, r);
                matches!(&x, Value::Array(all) if !all.is_empty())
            }
            _ => false,
        };
        if !fits {
            continue;
        }
        some = true;
        let whole = |v: &Value| crate::coerce::to_int32(v.number());
        match f {
            k::PIXEL_SIZE => {
                let size = whole(&x);
                if size <= 0 {
                    warn(e, format!("QFont::setPixelSize: Pixel size <= 0 ({size})"));
                }
                x = size.into();
            }
            k::POINT_SIZE if x.number().is_nan() || x.number() <= 0.0 => {
                warn(e, format!("QFont::setPointSize: Point size <= 0 ({}), must be greater than 0", whole(&x)));
            }
            k::WEIGHT => tell_weight(e, x.number()),
            _ => {}
        }
        if f == k::POINT_SIZE && x.number().is_nan() {
            continue;
        }
        font = valuetype::set(&font, f, &x).unwrap_or(font);
    }
    if !some {
        return Err(Error::new("Qt.font(): Invalid argument: no valid font subproperties specified"));
    }
    Ok(font)
}

/// Features and axes by their tags of four characters.
fn tags(e: &Engine, f: crate::Atom, from: &crate::js::JsRef) -> Value {
    let what = if f == k::AXES { "variable axis" } else { "font feature" };
    let mut all = e.js().entries(from);
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let mut kept = Vec::new();
    for (tag, v) in all {
        if tag.len() == 4 {
            kept.push(Value::from(vec![Value::String(tag), Value::Number(v.number())]));
        } else {
            warn(e, "The tag name must be exactly 4 characters long!".into());
            warn(e, format!("Invalid {what} \"{tag}\" ignored"));
        }
    }
    Value::from(kept)
}

pub(crate) fn matrix(o: &Obj, a: &[Value]) -> R {
    let listed = match a {
        [] => {
            let mut m = [0.0; 16];
            (0..4).for_each(|i| m[i * 5] = 1.0);
            return Ok(Value::Matrix(Rc::new(m)));
        }
        [one] => match crate::coerce::to(o.engine(), &crate::types::PropTy::Native(Ty::Array), one.clone()) {
            Ok(Value::Array(all)) if matches!(one, Value::Js(_) | Value::Array(_)) => all.to_vec(),
            _ => Vec::new(),
        },
        all => all.to_vec(),
    };
    let all: Result<[f32; 16], _> = listed.iter().map(|v| v.number() as f32).collect::<Vec<_>>().try_into();
    all.map(|m| Value::Matrix(Rc::new(m)))
        .map_err(|_| Error::new("Qt.matrix4x4(): Invalid argument: not a valid matrix4x4 values array"))
}

pub(crate) fn escape(_: &Obj, a: &[Value]) -> R {
    let text = a[0].text().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    Ok(Value::from(text))
}
