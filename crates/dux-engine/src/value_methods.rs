//! QML keeps matrices in row order. Convert at the boundary with glam.
use crate::types::Ty;
use crate::{Engine, Error, Value, signature};
use glam::{Mat4, Quat, Vec3, Vec4};
use std::rc::Rc;

pub const METHODS: &[&str] = &[
    "toString",
    "alpha",
    "lighter",
    "darker",
    "tint",
    "plus",
    "minus",
    "times",
    "dotProduct",
    "crossProduct",
    "length",
    "normalized",
    "fuzzyEquals",
    "toVector2d",
    "toVector3d",
    "toVector4d",
    "translate",
    "rotate",
    "scale",
    "lookAt",
    "transposed",
    "inverted",
    "determinant",
    "row",
    "column",
    "conjugated",
    "map",
    "mapRect",
    "toEulerAngles",
];

fn matrix(m: &[f32; 16]) -> Mat4 {
    Mat4::from_cols_array(m).transpose()
}
fn mat(m: Mat4) -> Value {
    Value::Matrix(Rc::new(m.transpose().to_cols_array()))
}
fn quaternion([w, x, y, z]: [f32; 4]) -> Quat {
    Quat::from_xyzw(x, y, z, w)
}
fn quat(q: Quat) -> Value {
    Value::Quat([q.w, q.x, q.y, q.z])
}
fn vector(v: &Value) -> Option<Vec4> {
    Some(match v {
        Value::Vec2([x, y]) => Vec4::new(*x, *y, 0., 0.),
        Value::Vec3(a) => Vec3::from_array(*a).extend(0.),
        Value::Vec4(a) => Vec4::from_array(*a),
        Value::Quat(a) => Vec4::from(quaternion(*a)),
        _ => return None,
    })
}
fn fuzzy(a: &[f32], b: &[f32], epsilon: Option<&Value>) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (x - y).abs() <= epsilon.map_or_else(|| x.abs().min(y.abs()) * 1e-5, |v| v.number().abs() as f32))
}

fn is_list(e: &Engine, v: &Value) -> bool {
    match v {
        Value::Array(_) | Value::List(_) => true,
        Value::Js(r) => e.js().is_array(r),
        _ => false,
    }
}

/// The arguments of a method of a vector, quaternion or matrix as the function that takes them gets them.
fn arguments(e: &Engine, v: &Value, method: &str, args: &[Value]) -> Result<Option<Vec<Value>>, Error> {
    use Value::*;
    let (own, name, others): (_, _, &[&str]) = match v {
        Vec2(_) => (Ty::Vec2, "QVector2D", &[]),
        Vec3(_) => (Ty::Vec3, "QVector3D", &["QMatrix4x4"]),
        Vec4(_) => (Ty::Vec4, "QVector4D", &["QMatrix4x4"]),
        Quat(_) => (Ty::Quat, "QQuaternion", &["QVector3D"]),
        Matrix(_) => (Ty::Matrix, "QMatrix4x4", &["QVector3D", "QVector4D"]),
        _ => return Ok(None),
    };
    let most = match method {
        "length" | "normalized" | "toVector2d" | "toVector3d" | "toVector4d" => 0,
        "plus" | "minus" | "times" | "dotProduct" | "crossProduct" => 1,
        "fuzzyEquals" => 2,
        _ => return Ok(None),
    };
    let mut all = args.to_vec();
    match all.first_mut() {
        _ if most == 0 => {}
        None if method == "times" => {
            let all = ["double", name]
                .iter()
                .chain(others)
                .map(|t| format!("\n    times({t})"))
                .collect::<std::string::String>();
            return Err(Error::new(format!("Unable to determine callable overload.  Candidates are:{all}")));
        }
        None => return Err(Error::new("Insufficient arguments")),
        Some(a) if method == "times" => {
            let fits = match a {
                Vec3(_) => matches!(v, Vec3(_) | Quat(_) | Matrix(_)),
                Vec4(_) => matches!(v, Vec4(_) | Matrix(_)),
                Matrix(_) => matches!(v, Vec3(_) | Vec4(_) | Matrix(_)),
                _ => std::mem::discriminant(a) == std::mem::discriminant(v),
            };
            if !fits {
                // A list goes to the function whose parameter could be built from one, and builds nothing.
                *a = match v {
                    _ if !is_list(e, a) => Number(signature::number(e, a)),
                    Vec2(_) => Number(signature::number(e, a)),
                    Quat(_) => Vec3([0.; 3]),
                    Matrix(_) => Vec4([0.; 4]),
                    _ => mat(Mat4::IDENTITY),
                };
            }
        }
        // The identity matrix, not one of zeros.
        Some(a @ (Undefined | Null)) if own == Ty::Matrix => {
            crate::coerce::not_built(e, own, &e.js().text(a));
            *a = mat(Mat4::IDENTITY);
        }
        Some(a @ Color(_)) if own == Ty::Vec4 => *a = Vec4([0.; 4]),
        Some(a) => *a = crate::coerce::as_argument(e, own, a).map_err(|_| signature::refused(e, 0, name, a))?,
    }
    if all.len() > most {
        signature::too_many(e, all.len() - most);
    }
    Ok(Some(all))
}

pub fn call(
    e: &Engine,
    v: &Value,
    method: &str,
    args: &[Value],
    write: &mut Option<Value>,
) -> Result<Option<Value>, Error> {
    let fitting = arguments(e, v, method, args)?;
    Ok(apply(e, v, method, fitting.as_deref().unwrap_or(args), write))
}

fn apply(e: &Engine, v: &Value, method: &str, args: &[Value], write: &mut Option<Value>) -> Option<Value> {
    use Value::*;
    let a = args.first().unwrap_or(&Undefined);
    let factor = |default| args.first().map_or(default, |x| x.number() as f32);
    let xyz = |v: &Value| vector(v).map(|p| p.truncate());
    let v3 = |p: glam::Vec3| Vec3(p.to_array());
    let v4 = |p: glam::Vec4| Vec4(p.to_array());
    if method == "toString" {
        return Some(Value::str(v.to_string()));
    }
    Some(match v {
        Color(c) if matches!(method, "alpha" | "lighter" | "darker" | "tint") => {
            crate::qt_values::changed(e, *c, method, args)
        }
        Matrix(raw) => {
            let m = matrix(raw);
            let other = || if let Matrix(b) = a { Some(matrix(b)) } else { None };
            let index = || (a.number() as usize).min(3);
            match method {
                "plus" => mat(m + other()?),
                "minus" => mat(m - other()?),
                "times" | "map" => match a {
                    Matrix(_) => mat(m * other()?),
                    Vec3(_) => v3(m.project_point3(xyz(a)?)),
                    Vec4(_) => v4(m * vector(a)?),
                    Point(p) => {
                        let r = m.project_point3(glam::Vec3::new(p.x as f32, p.y as f32, 0.));
                        Point(dux_scene::Point::new(r.x.into(), r.y.into()))
                    }
                    _ => mat(m * factor(1.)),
                },
                "mapRect" => {
                    let Rect(r) = a else { return None };
                    let mut lo = glam::Vec3::splat(f32::INFINITY);
                    let mut hi = -lo;
                    for x in [r.x, r.right()] {
                        for y in [r.y, r.bottom()] {
                            let p = m.project_point3(glam::Vec3::new(x as f32, y as f32, 0.));
                            lo = lo.min(p);
                            hi = hi.max(p);
                        }
                    }
                    Value::rect(dux_scene::Rect::new(
                        lo.x.into(),
                        lo.y.into(),
                        (hi.x - lo.x).into(),
                        (hi.y - lo.y).into(),
                    ))
                }
                "determinant" => m.determinant().into(),
                "transposed" => mat(m.transpose()),
                "inverted" => mat(if m.determinant() == 0. { Mat4::IDENTITY } else { m.inverse() }),
                "row" => v4(m.row(index())),
                "column" => v4(m.col(index())),
                "fuzzyEquals" => Bool(fuzzy(&m.to_cols_array(), &other()?.to_cols_array(), args.get(1))),
                _ => {
                    let transform = match method {
                        "translate" => Mat4::from_translation(xyz(a)?),
                        "scale" => Mat4::from_scale(match a {
                            Vec2(_) => xyz(a)?.truncate().extend(1.),
                            Vec3(_) => xyz(a)?,
                            _ if args.len() >= 2 => glam::Vec3::new(
                                factor(1.),
                                args[1].number() as f32,
                                args.get(2).map_or(1., |v| v.number() as f32),
                            ),
                            _ => glam::Vec3::splat(factor(1.)),
                        }),
                        "rotate" => {
                            if let Quat(q) = a {
                                Mat4::from_quat(quaternion(*q))
                            } else {
                                let axis = xyz(args.get(1)?)?.try_normalize()?;
                                rotation(axis, factor(0.))
                            }
                        }
                        "lookAt" => Mat4::look_at_rh(xyz(a)?, xyz(args.get(1)?)?, xyz(args.get(2)?)?),
                        _ => return None,
                    };
                    *write = Some(mat(m * transform));
                    Undefined
                }
            }
        }
        _ => {
            let p = vector(v)?;
            let other = || vector(a);
            let wrap = |p: glam::Vec4| match v {
                Vec2(_) => Vec2([p.x, p.y]),
                Vec3(_) => v3(p.truncate()),
                Quat(_) => quat(glam::Quat::from_vec4(p)),
                _ => v4(p),
            };
            let q = glam::Quat::from_vec4(p);
            match method {
                "plus" => wrap(p + other()?),
                "minus" => wrap(p - other()?),
                "times" => match (v, a) {
                    (Quat(_), Quat(b)) => quat(q * quaternion(*b)),
                    (Quat(_), Vec3(_)) => v3(q * xyz(a)?),
                    (Vec3(_), Matrix(m)) => v3(matrix(m).transpose().project_point3(p.truncate())),
                    (Vec4(_), Matrix(m)) => v4(matrix(m).transpose() * p),
                    (_, Number(_)) => wrap(p * factor(1.)),
                    _ => wrap(p * other()?),
                },
                "fuzzyEquals" => Bool(fuzzy(&p.to_array(), &other()?.to_array(), args.get(1))),
                "dotProduct" => p.dot(other()?).into(),
                "crossProduct" => v3(p.truncate().cross(xyz(a)?)),
                "length" => p.length().into(),
                "normalized" => wrap(p.normalize_or_zero()),
                "toVector2d" => Vec2([p.x, p.y]),
                "toVector3d" => v3(p.truncate()),
                "toVector4d" => v4(p),
                "conjugated" => quat(q.conjugate()),
                "inverted" => {
                    if p.length_squared() == 0. {
                        wrap(p)
                    } else {
                        quat(q.conjugate() / p.length_squared())
                    }
                }
                "toEulerAngles" => {
                    let (y, x, z) = q.to_euler(glam::EulerRot::YXZ);
                    Vec3([x.to_degrees(), y.to_degrees(), z.to_degrees()])
                }
                _ => return None,
            }
        }
    })
}

// Quarter turns about a coordinate axis must preserve zeros exactly.
fn rotation(axis: Vec3, degrees: f32) -> Mat4 {
    let matrix = Mat4::from_axis_angle(axis, degrees.to_radians());
    if degrees % 90. == 0. && [Vec3::X, Vec3::Y, Vec3::Z].contains(&axis.abs()) {
        Mat4::from_cols_array(&matrix.to_cols_array().map(f32::round))
    } else {
        matrix
    }
}

/// Host methods share a prototype. Hide overloads that this receiver doesn't have.
pub fn hidden(v: &Value, name: &str) -> bool {
    use Value::*;
    let vector = matches!(v, Vec2(_) | Vec3(_) | Vec4(_) | Quat(_));
    !match name {
        "alpha" | "lighter" | "darker" | "tint" => matches!(v, Color(_)),
        "plus" | "minus" | "times" | "fuzzyEquals" => vector || matches!(v, Matrix(_)),
        "dotProduct" | "length" | "normalized" => vector,
        "crossProduct" => matches!(v, Vec3(_)),
        "toVector2d" => matches!(v, Vec3(_) | Vec4(_)),
        "toVector3d" => matches!(v, Vec2(_) | Vec4(_)),
        "toVector4d" => matches!(v, Vec2(_) | Vec3(_) | Quat(_)),
        "inverted" => matches!(v, Matrix(_) | Quat(_)),
        "conjugated" | "toEulerAngles" => matches!(v, Quat(_)),
        "translate" | "rotate" | "scale" | "lookAt" | "transposed" | "determinant" | "row" | "column" | "map"
        | "mapRect" => matches!(v, Matrix(_)),
        _ => true,
    }
}
