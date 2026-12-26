//! The fields of colours, fonts, points and other values that aren't objects.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_scene::{Caps, Color, Hinting, Point, Rect, Size};

use crate::atom::{Atom, known as k};
use crate::color;
use crate::font_string::part;
use crate::value::Value;

/// The fields in the order `for (let f in value)` gives them. Empty for what isn't a value type.
pub fn fields(v: &Value) -> &'static [Atom] {
    match v {
        Value::Color(_) => &[
            k::R,
            k::G,
            k::B,
            k::A,
            k::HSV_HUE,
            k::HSV_SATURATION,
            k::HSV_VALUE,
            k::HSL_HUE,
            k::HSL_SATURATION,
            k::HSL_LIGHTNESS,
            k::VALID,
            k::RGBA,
        ],
        Value::Point(_) | Value::IntPoint(_) | Value::Vec2(_) => &[k::X, k::Y],
        Value::Size(_) | Value::IntSize(_) => &[k::WIDTH, k::HEIGHT],
        Value::Rect(_) => &[k::X, k::Y, k::WIDTH, k::HEIGHT, k::LEFT, k::RIGHT, k::TOP, k::BOTTOM],
        Value::Vec3(_) => &[k::X, k::Y, k::Z],
        Value::Vec4(_) => &[k::X, k::Y, k::Z, k::W],
        Value::Quat(_) => &[k::SCALAR, k::X, k::Y, k::Z],
        Value::Font(_) => &[
            k::FAMILY,
            k::STYLE_NAME,
            k::BOLD,
            k::WEIGHT,
            k::ITALIC,
            k::UNDERLINE,
            k::OVERLINE,
            k::STRIKEOUT,
            k::POINT_SIZE,
            k::PIXEL_SIZE,
            k::CAPITALIZATION,
            k::LETTER_SPACING,
            k::WORD_SPACING,
            k::HINTING,
            k::KERNING,
            k::PREFER_SHAPING,
            k::FEATURES,
            k::AXES,
            k::CONTEXT_MERGING,
            k::TYPOGRAPHIC_LINE,
        ],
        Value::Matrix(_) => MATRIX.with(|m| *m),
        Value::Easing(_) => &[k::TYPE, k::AMPLITUDE, k::OVERSHOOT, k::PERIOD, k::BEZIER],
        _ => &[],
    }
}

thread_local! {
    static MATRIX: &'static [Atom] = {
        let names = (1..5).flat_map(|r| (1..5).map(move |c| Atom::new(&format!("m{r}{c}"))));
        Box::leak(names.collect())
    };
    static LOGICAL_DPI: Cell<f64> = const { Cell::new(96.0) };
    static BASE_FONT: RefCell<Option<Rc<crate::Font>>> = const { RefCell::new(None) };
}

/// The application's font, with which every `font` property starts. For the engines of this thread.
pub fn set_base_font(font: crate::Font) {
    BASE_FONT.set(Some(Rc::new(font)));
}

pub fn base_font() -> Rc<crate::Font> {
    BASE_FONT.with_borrow_mut(|f| f.get_or_insert_default().clone())
}

/// Pixels an inch, which only the platform knows: 96, and 72 in macOS's windows. For the engines of this thread.
pub fn set_logical_dpi(dpi: f64) {
    LOGICAL_DPI.set(dpi);
}

pub fn logical_dpi() -> f64 {
    LOGICAL_DPI.get()
}

/// Of a font's size.
pub fn pixels_per_point() -> f32 {
    (LOGICAL_DPI.get() / 72.0) as f32
}

pub fn get(v: &Value, f: Atom) -> Option<Value> {
    let n = |x: f32| Value::Number(f64::from(x));
    let axis = |v: &[f32]| [k::X, k::Y, k::Z, k::W].iter().position(|a| *a == f).and_then(|i| v.get(i)).map(|x| n(*x));
    Some(match v {
        Value::Color(c) => match f {
            k::R => n(c.r),
            k::G => n(c.g),
            k::B => n(c.b),
            k::A => n(c.a),
            k::HSV_HUE => n(color::to_hsv(*c).0),
            k::HSV_SATURATION => n(color::to_hsv(*c).1),
            k::HSV_VALUE => n(color::to_hsv(*c).2),
            k::HSL_HUE => n(color::to_hsl(*c).0),
            k::HSL_SATURATION => n(color::to_hsl(*c).1),
            k::HSL_LIGHTNESS => n(color::to_hsl(*c).2),
            k::VALID => Value::Bool(true),
            k::RGBA => i32::from_be_bytes([c.a, c.r, c.g, c.b].map(|v| (v * 255.).round() as u8)).into(),
            _ => return None,
        },
        Value::Point(p) | Value::IntPoint(p) => match f {
            k::X => p.x.into(),
            k::Y => p.y.into(),
            _ => return None,
        },
        Value::Size(s) | Value::IntSize(s) => match f {
            k::WIDTH => s.w.into(),
            k::HEIGHT => s.h.into(),
            _ => return None,
        },
        Value::Rect(r) => match f {
            k::X | k::LEFT => r.x.into(),
            k::Y | k::TOP => r.y.into(),
            k::WIDTH => r.w.into(),
            k::HEIGHT => r.h.into(),
            k::RIGHT => r.right().into(),
            k::BOTTOM => r.bottom().into(),
            _ => return None,
        },
        Value::Vec2(v) => return axis(v),
        Value::Vec3(v) => return axis(v),
        Value::Vec4(v) => return axis(v),
        Value::Quat(v) => {
            return if f == k::SCALAR {
                Some(n(v[0]))
            } else if f == k::W {
                None
            } else {
                axis(&v[1..])
            };
        }
        Value::Matrix(m) => {
            // m11 to m44, row first.
            let name = f.str();
            let b = name.as_bytes();
            let digit = |c: u8| (b'1'..=b'4').contains(&c).then(|| usize::from(c - b'1'));
            return match b {
                [b'm', r, c] => Some(n(m[digit(*r)? * 4 + digit(*c)?])),
                _ => None,
            };
        }
        Value::Font(font) => font_get(font, f)?,
        Value::Easing(e) => match f {
            k::TYPE => Value::from(e.kind),
            k::AMPLITUDE => e.amplitude.into(),
            k::OVERSHOOT => e.overshoot.into(),
            k::PERIOD => e.period.into(),
            k::BEZIER => Value::from(e.bezier.iter().map(|x| Value::Number(*x)).collect::<Vec<_>>()),
            _ => return None,
        },
        _ => return None,
    })
}

fn font_get(font: &crate::Font, f: Atom) -> Option<Value> {
    Some(match f {
        k::FAMILY => font.families.first().cloned().unwrap_or_else(|| Rc::from("")).into(),
        k::FAMILIES => font.families.iter().cloned().map(Value::String).collect::<Vec<_>>().into(),
        k::STYLE_NAME => Value::String(font.style.clone()),
        k::BOLD => (font.weight > 500).into(),
        k::WEIGHT => u32::from(font.weight).into(),
        k::ITALIC => font.italic.into(),
        k::UNDERLINE => font.underline.into(),
        k::OVERLINE => font.overline.into(),
        k::STRIKEOUT => font.strikeout.into(),
        k::PIXEL_SIZE => f64::from(font.pixel_size).trunc().into(),
        k::POINT_SIZE => font.points.unwrap_or_else(|| f64::from(font.pixel_size / pixels_per_point())).into(),
        k::STRETCH => u32::from(font.stretch).into(),
        k::CAPITALIZATION => (font.caps as i32).into(),
        k::LETTER_SPACING => font.letter_spacing.into(),
        k::WORD_SPACING => font.word_spacing.into(),
        k::HINTING => (font.hinting as i32).into(),
        k::KERNING => font.kerning.into(),
        k::PREFER_SHAPING => font.shaping.into(),
        k::CONTEXT_MERGING => font.context_merging.into(),
        k::TYPOGRAPHIC_LINE => font.typographic_line.into(),
        // Tags with values: a list of pairs here, an object in JavaScript.
        k::FEATURES => tags(font.features.iter().map(|(t, v)| (t, f64::from(*v)))),
        k::AXES => tags(font.axes.iter().map(|(t, v)| (t, f64::from(*v)))),
        _ => return None,
    })
}

fn tags<'a>(of: impl Iterator<Item = (&'a [u8; 4], f64)>) -> Value {
    of.map(|(t, v)| Value::from(vec![Value::str(String::from_utf8_lossy(t)), Value::Number(v)]))
        .collect::<Vec<_>>()
        .into()
}

fn read_tags(v: &Value) -> Option<Vec<([u8; 4], f64)>> {
    let Value::Array(pairs) = v else { return None };
    pairs
        .iter()
        .map(|p| match p {
            Value::Array(p) if p.len() == 2 => {
                Some((<[u8; 4]>::try_from(p[0].as_str()?.as_bytes()).ok()?, p[1].as_number()?))
            }
            _ => None,
        })
        .collect()
}

/// What a field of a value type holds.
#[derive(Clone, Copy, PartialEq)]
pub enum Field {
    Real,
    Int,
    Bool,
    String,
    List,
}

impl Field {
    /// As Qt's messages name it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Real => "double",
            Self::Int => "int",
            Self::Bool => "bool",
            Self::String => "QString",
            Self::List => "QVariantList",
        }
    }

    /// What `undefined` becomes when code writes it.
    pub fn nothing(self) -> Value {
        match self {
            Self::Real => Value::Number(f64::NAN),
            Self::Int => Value::Number(0.0),
            Self::Bool => Value::Bool(false),
            Self::String => Value::str(""),
            Self::List => Value::Undefined,
        }
    }
}

pub fn field_type(v: &Value, f: Atom) -> Option<Field> {
    let has = fields(v).contains(&f) || matches!(v, Value::Matrix(_)) && get(v, f).is_some();
    has.then_some(match v {
        Value::IntPoint(_) | Value::IntSize(_) => Field::Int,
        Value::Font(_) => match f {
            k::FAMILY | k::STYLE_NAME => Field::String,
            k::BOLD | k::ITALIC | k::UNDERLINE | k::OVERLINE | k::STRIKEOUT | k::KERNING => Field::Bool,
            k::PREFER_SHAPING | k::CONTEXT_MERGING | k::TYPOGRAPHIC_LINE => Field::Bool,
            k::PIXEL_SIZE | k::WEIGHT | k::STRETCH | k::CAPITALIZATION | k::HINTING => Field::Int,
            k::FAMILIES | k::FEATURES | k::AXES => Field::List,
            _ => Field::Real,
        },
        Value::Easing(_) => match f {
            k::TYPE => Field::Int,
            k::BEZIER => Field::List,
            _ => Field::Real,
        },
        _ => Field::Real,
    })
}

/// A copy of `v` with a field replaced. `None` when it has no such field, or the value doesn't fit.
pub fn set(v: &Value, f: Atom, x: &Value) -> Option<Value> {
    let real = field_type(v, f)? == Field::Real;
    let num = || match x {
        Value::Undefined | Value::Url(_) => None,
        Value::Date(ms) if real => Some(*ms),
        Value::Js(_) => real.then_some(f64::NAN),
        Value::Null if !real => None,
        _ => Some(x.number()).filter(|n| real || !n.is_nan()),
    };
    let whole = || num().map(crate::coerce::whole);
    let axis = |v: &mut [f32], names: &[Atom]| {
        let i = names.iter().position(|a| *a == f)?;
        *v.get_mut(i)? = num()? as f32;
        Some(())
    };
    const XYZW: &[Atom] = &[k::X, k::Y, k::Z, k::W];
    Some(match v {
        Value::Color(c) => Value::Color(color_set(*c, f, num().map(|n| if n.is_nan() { 0.0 } else { n })? as f32)?),
        Value::Point(p) => Value::Point(match f {
            k::X => Point { x: num()?, ..*p },
            k::Y => Point { y: num()?, ..*p },
            _ => return None,
        }),
        Value::Size(s) => Value::Size(match f {
            k::WIDTH => Size { w: num()?, ..*s },
            k::HEIGHT => Size { h: num()?, ..*s },
            _ => return None,
        }),
        Value::IntPoint(p) => Value::IntPoint(match f {
            k::X => Point { x: whole()?, ..*p },
            k::Y => Point { y: whole()?, ..*p },
            _ => return None,
        }),
        Value::IntSize(s) => Value::IntSize(match f {
            k::WIDTH => Size { w: whole()?, ..*s },
            k::HEIGHT => Size { h: whole()?, ..*s },
            _ => return None,
        }),
        Value::Rect(r) => Value::rect(match f {
            k::X => Rect { x: num()?, ..**r },
            k::Y => Rect { y: num()?, ..**r },
            k::WIDTH => Rect { w: num()?, ..**r },
            k::HEIGHT => Rect { h: num()?, ..**r },
            _ => return None,
        }),
        Value::Vec2(v) => {
            let mut v = *v;
            axis(&mut v, XYZW)?;
            Value::Vec2(v)
        }
        Value::Vec3(v) => {
            let mut v = *v;
            axis(&mut v, XYZW)?;
            Value::Vec3(v)
        }
        Value::Vec4(v) => {
            let mut v = *v;
            axis(&mut v, XYZW)?;
            Value::Vec4(v)
        }
        Value::Quat(v) => {
            let mut v = *v;
            axis(&mut v, &[k::SCALAR, k::X, k::Y, k::Z])?;
            Value::Quat(v)
        }
        Value::Matrix(m) => {
            let name = f.str();
            let [b'm', r @ b'1'..=b'4', c @ b'1'..=b'4'] = name.as_bytes() else { return None };
            let mut m = **m;
            m[usize::from((r - 49) * 4 + c - 49)] = num()? as f32;
            Value::Matrix(Rc::new(m))
        }
        Value::Font(font) => {
            let mut font = crate::Font::clone(font);
            font_set(&mut font, f, x, num)?;
            Value::Font(Rc::new(font))
        }
        Value::Easing(e) => {
            let mut e = crate::value::Easing::clone(e);
            match f {
                k::TYPE => e.kind = num()? as u32,
                k::AMPLITUDE => e.amplitude = num()?,
                k::OVERSHOOT => e.overshoot = num()?,
                k::PERIOD => e.period = num()?,
                k::BEZIER => match x {
                    Value::Array(a) => {
                        e.bezier = a.iter().map(Value::number).collect();
                        // `Easing.BezierSpline`, which is what a curve is for.
                        e.kind = 45;
                    }
                    _ => return None,
                },
                _ => return None,
            }
            Value::Easing(Rc::new(e))
        }
        _ => return None,
    })
}

fn color_set(c: Color, f: Atom, n: f32) -> Option<Color> {
    let n = color::channel(n);
    let ((h, s, v), (h2, s2, l)) = (color::to_hsv(c), color::to_hsl(c));
    Some(match f {
        k::R => Color { r: n, ..c },
        k::G => Color { g: n, ..c },
        k::B => Color { b: n, ..c },
        k::A => Color { a: n, ..c },
        k::HSV_HUE => color::from_hsv(n, s, v, c.a),
        k::HSV_SATURATION => color::from_hsv(h, n, v, c.a),
        k::HSV_VALUE => color::from_hsv(h, s, n, c.a),
        k::HSL_HUE => color::from_hsl(n, s2, l, c.a),
        k::HSL_SATURATION => color::from_hsl(h2, n, l, c.a),
        k::HSL_LIGHTNESS => color::from_hsl(h2, s2, n, c.a),
        _ => return None,
    })
}

/// What C++ makes a string of.
fn text_of(x: &Value) -> Option<Rc<str>> {
    Some(match x {
        Value::Number(n) if n.is_nan() => "nan".into(),
        Value::Number(n) if n.is_infinite() => if *n > 0. { "inf" } else { "-inf" }.into(),
        Value::Null => "".into(),
        Value::Number(_) | Value::Bool(_) => x.text(),
        // A character for each element.
        Value::Array(a) => {
            let unit = |v: &Value| match v {
                Value::String(s) => s.encode_utf16().next().unwrap_or_default(),
                v => crate::coerce::to_int32(v.number()) as u16,
            };
            String::from_utf16_lossy(&a.iter().map(unit).collect::<Vec<_>>()).into()
        }
        _ => x.as_str()?.clone(),
    })
}

fn font_set(font: &mut crate::Font, f: Atom, x: &Value, num: impl Fn() -> Option<f64>) -> Option<()> {
    let given = match f {
        k::FAMILY => {
            let name = &text_of(x)?;
            let named = (!name.is_empty()).then_some(name);
            // A write takes a copy of what fonts share, so only for something new.
            if !font.families.iter().eq(named) {
                font.families = named.cloned().into_iter().collect();
            }
            part::FAMILY
        }
        k::FAMILIES => {
            let Value::Array(a) = x else { return None };
            font.families = a.iter().filter_map(|v| v.as_str().cloned()).collect();
            part::FAMILY
        }
        k::STYLE_NAME => {
            font.style = text_of(x)?;
            part::STYLE
        }
        _ if matches!(x, Value::Url(_)) => return None,
        k::BOLD => {
            let weight = if x.truthy() { 700 } else { 400 };
            if font.weight != weight {
                font.weight = weight;
            }
            part::WEIGHT
        }
        k::WEIGHT => {
            let weight = num()?.round().clamp(1.0, 1000.0) as u16;
            if font.weight != weight {
                font.weight = weight;
            }
            part::WEIGHT
        }
        k::ITALIC => {
            if font.italic != x.truthy() {
                font.italic = x.truthy();
            }
            part::ITALIC
        }
        k::UNDERLINE => {
            font.underline = x.truthy();
            part::UNDERLINE
        }
        k::OVERLINE => {
            font.overline = x.truthy();
            part::OVERLINE
        }
        k::STRIKEOUT => {
            font.strikeout = x.truthy();
            part::STRIKEOUT
        }
        // Sizes that aren't positive are ignored, with a warning in Qt.
        k::PIXEL_SIZE => {
            let n = num()?.round();
            if n <= 0.0 {
                return Some(());
            }
            font.points = None;
            if font.pixel_size != n as f32 {
                font.pixel_size = n as f32;
            }
            part::SIZE
        }
        k::POINT_SIZE => {
            let n = num()?;
            if n <= 0.0 {
                return Some(());
            }
            font.points = Some(n);
            font.pixel_size = n as f32 * pixels_per_point();
            part::SIZE
        }
        k::STRETCH => {
            font.stretch = num()?.clamp(1.0, 4000.0) as u16;
            part::STRETCH
        }
        k::CAPITALIZATION => {
            font.caps = match num()? as i32 {
                1 => Caps::AllUppercase,
                2 => Caps::AllLowercase,
                3 => Caps::SmallCaps,
                4 => Caps::Capitalize,
                _ => Caps::Mixed,
            };
            part::CAPS
        }
        k::LETTER_SPACING => {
            font.absolute_spacing = true;
            font.letter_spacing = num().map(|n| if n.is_nan() { 0.0 } else { n })? as f32;
            part::LETTER_SPACING
        }
        k::WORD_SPACING => {
            font.word_spacing = num().map(|n| if n.is_nan() { 0.0 } else { n })? as f32;
            part::WORD_SPACING
        }
        k::HINTING => {
            font.hinting = match num()? as i32 {
                1 => Hinting::None,
                2 => Hinting::Vertical,
                3 => Hinting::Full,
                _ => Hinting::Default,
            };
            part::HINTING
        }
        k::KERNING => {
            font.kerning = x.truthy();
            part::KERNING
        }
        k::PREFER_SHAPING => {
            font.shaping = x.truthy();
            part::SHAPING
        }
        k::CONTEXT_MERGING => {
            font.context_merging = x.truthy();
            part::CONTEXT_MERGING
        }
        k::TYPOGRAPHIC_LINE => {
            font.typographic_line = x.truthy();
            part::TYPOGRAPHIC_LINE
        }
        k::FEATURES => {
            font.features = read_tags(x)?.into_iter().map(|(t, v)| (t, v as u32)).collect();
            part::FEATURES
        }
        k::AXES => {
            font.axes = read_tags(x)?.into_iter().map(|(t, v)| (t, v as f32)).collect();
            part::AXES
        }
        _ => return None,
    };
    font.given |= given;
    Some(())
}

/// Reads a literal such as `"10,20"` or `"0,0,100x50"` for a point, size or rectangle.
pub fn parse_numbers(s: &str, separators: &[char]) -> Option<Vec<f64>> {
    let mut out = Vec::new();
    let mut rest = s;
    for sep in separators {
        let (a, b) = rest.split_once(*sep)?;
        out.push(a.trim().parse().ok()?);
        rest = b;
    }
    out.push(rest.trim().parse().ok()?);
    Some(out)
}
