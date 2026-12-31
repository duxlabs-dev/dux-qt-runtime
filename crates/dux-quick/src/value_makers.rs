//! The singletons `Color` and `PlanarTransform`, which make values.

use dux_engine::qt_values::{changed, strict_hue};
use dux_engine::{Engine, Error, Value, builtin::QT_OBJECT, class, color};
use dux_scene::{Affine, Color};

type R = Result<Value, Error>;

class! {
    pub COLOR "QQuickColor": QT_OBJECT, mod colors {
        kind: Kind::Singleton;
        props {}
        methods {
            "rgba(double,double,double,double)" => |o, a| numbers(a, 4, |n| rgba(o.engine(), [n(0), n(1), n(2), n(3)]));
            "hsla(double,double,double,double)" => |o, a| numbers(a, 4, |n| strict_hue(o.engine(), "fromHslF", [n(0), n(1), n(2), n(3)]));
            "hsva(double,double,double,double)" => |o, a| numbers(a, 4, |n| strict_hue(o.engine(), "fromHsvF", [n(0), n(1), n(2), n(3)]));
            "fromString(QString)" => |_, a| {
                let name = need(a, 1)?[0].text();
                let c = color::parse(&name);
                c.map(Value::Color).ok_or_else(|| Error::new(format!("\"{name}\" is not a valid color name")))
            };
            "equal(QColor,QColor)" => |_, a| Ok((color_at(need(a, 2)?, 0)? == color_at(a, 1)?).into());
            "transparent(QColor,double)" => |o, a| Ok(changed(o.engine(), color_at(a, 0)?, "alpha", &a[1..]));
            "blend(QColor,QColor,double)" => |o, a| {
                let factor = number(a, 2);
                if factor.is_nan() {
                    o.engine().warn(&Error::new("NaN given as argument to Color.blend()"));
                    return Ok(Color::BLACK.into());
                }
                Ok(blend(color_at(a, 0)?, color_at(a, 1)?, factor).into())
            };
            "darker(QColor,double)" => |o, a| Ok(changed(o.engine(), color_at(a, 0)?, "darker", &a[1..]));
            "lighter(QColor,double)" => |o, a| Ok(changed(o.engine(), color_at(a, 0)?, "lighter", &a[1..]));
            "tint(QColor,QColor)" => |_, a| Ok(color::tint(color_at(need(a, 2)?, 0)?, color_at(a, 1)?).into());
        }
    }
}

class! {
    pub PLANAR_TRANSFORM "QQuickPlanarTransform": QT_OBJECT, mod planar {
        kind: Kind::Singleton;
        props {}
        methods {
            "identity()" => |_, _| Ok(matrix(Affine::IDENTITY));
            "fromAffineMatrix(float,float,float,float,float,float)" => |_, a| {
                let n = |i| f64::from(number(a, i));
                need(a, 6).map(|_| matrix(Affine([n(0), n(1), n(2), n(3), n(4), n(5)])))
            };
            "fromTranslate(float,float)" => |_, a| {
                need(a, 2).map(|_| matrix(Affine::translate(number(a, 0).into(), number(a, 1).into())))
            };
            "fromScale(float,float)(float,float,float)(float,float,float,float)" => |_, a| {
                need(a, 2).map(|_| around(a, 2, Affine::scale(number(a, 0).into(), number(a, 1).into())))
            };
            "fromRotate(float)(float,float)(float,float,float)" => |_, a| {
                need(a, 1).map(|_| around(a, 1, Affine::rotate(number(a, 0).into())))
            };
            "fromShear(float,float)(float,float,float)(float,float,float,float)" => |_, a| {
                need(a, 2).map(|_| around(a, 2, Affine([1.0, number(a, 1).into(), number(a, 0).into(), 1.0, 0.0, 0.0])))
            };
        }
    }
}

fn rgba(e: &Engine, c: [f32; 4]) -> Value {
    if c.iter().any(|v| v.is_nan()) {
        e.warn(&Error::new("QColor::fromRgbF: RGB parameters out of range"));
        return Color::BLACK.into();
    }
    color::clamped(c[0], c[1], c[2], c[3]).into()
}

fn need(a: &[Value], count: usize) -> Result<&[Value], Error> {
    if a.len() < count { Err(Error::new("Insufficient arguments")) } else { Ok(a) }
}

fn number(a: &[Value], i: usize) -> f32 {
    a.get(i).map_or(0.0, Value::number) as f32
}

fn numbers(a: &[Value], count: usize, f: impl FnOnce(&dyn Fn(usize) -> f32) -> Value) -> R {
    need(a, count).map(|a| f(&|i| number(a, i)))
}

fn color_at(a: &[Value], i: usize) -> Result<Color, Error> {
    let not = || Error::new("Could not convert argument to a color");
    a.get(i).and_then(Value::as_color).ok_or_else(not)
}

fn blend(a: Color, b: Color, factor: f32) -> Color {
    let part = factor.clamp(0.0, 1.0);
    let mix = |a: f32, b: f32| a + (b - a) * part;
    Color { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }
}

fn around(a: &[Value], origin: usize, m: Affine) -> Value {
    let (x, y) = (f64::from(number(a, origin)), f64::from(number(a, origin + 1)));
    matrix(Affine::translate(x, y).then_inner(m).then_inner(Affine::translate(-x, -y)))
}

fn matrix(Affine(m): Affine) -> Value {
    let mut all = [0.0; 16];
    for (at, n) in [(0, m[0]), (1, m[2]), (3, m[4]), (4, m[1]), (5, m[3]), (7, m[5]), (10, 1.0), (15, 1.0)] {
        all[at] = n as f32;
    }
    Value::Matrix(all.into())
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Color", &COLOR), ("PlanarTransform", &PLANAR_TRANSFORM)]);
    e.module("QtQuick").unwrap().since.borrow_mut().insert(dux_engine::Atom::new("Color"), (6, 12));
}
