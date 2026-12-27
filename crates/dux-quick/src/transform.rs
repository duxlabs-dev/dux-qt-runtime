//! The elements of `Item.transform`.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Obj, Slot, Value, WeakObj, class};
use dux_scene::Affine;

use crate::{item, projection::Projection};

class! {
    pub TRANSFORM "Transform": dux_engine::builtin::QT_OBJECT, mod base {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Belongs::default());
        methods { "update" => |o, _| { moved(o); Ok(Value::Undefined) }; }
    }
}

class! {
    pub TRANSLATE "Translate": TRANSFORM, mod translate {
        props { X "x": Ty::Real; Y "y": Ty::Real; }
    }
}

class! {
    pub SCALE "Scale": TRANSFORM, mod scale {
        tells: true;
        props {
            ORIGIN "origin": Ty::Vec3;
            X "xScale": Ty::Real => Def::Num(1.0);
            Y "yScale": Ty::Real => Def::Num(1.0);
            Z "zScale": Ty::Real => Def::Num(1.0);
        }
        signals { SCALED "scaleChanged"; }
    }
}

class! {
    pub ROTATION "Rotation": TRANSFORM, mod rotation {
        props { ORIGIN "origin": Ty::Vec3; ANGLE "angle": Ty::Real; AXIS "axis": Ty::Vec3 => Def::Vec3(0.0, 0.0, 1.0); DISTANCE "distanceToPlane": Ty::Real => Def::Num(1024.0); }
    }
}

class! {
    pub MATRIX "Matrix4x4": TRANSFORM, mod matrix4x4 {
        props { MATRIX "matrix": Ty::Matrix; }
    }
}

class! {
    pub SHEAR "Shear": TRANSFORM, mod shear {
        props {
            ORIGIN "origin": Ty::Vec3;
            X_FACTOR "xFactor": Ty::Real;
            Y_FACTOR "yFactor": Ty::Real;
            X_ANGLE "xAngle": Ty::Real;
            Y_ANGLE "yAngle": Ty::Real;
        }
    }
}

/// The items a transform is in the list of.
#[derive(Default)]
struct Belongs(RefCell<Vec<WeakObj>>);

impl dux_engine::Native for Belongs {
    dux_engine::renew!();

    fn changed(&self, t: &Obj, _slot: Slot, _: &Value) {
        moved(t);
    }
    fn announced(&self, t: &Obj, slot: Slot) {
        if t.is_class(&SCALE) && slot != scale::ORIGIN {
            t.emit(scale::SCALED, &[]);
        }
    }
}

fn moved(t: &Obj) {
    let Some(belongs) = t.state::<Belongs>() else { return };
    let items: Vec<_> = belongs.0.borrow().iter().filter_map(WeakObj::upgrade).collect();
    items.iter().for_each(item::turned);
}

pub(crate) fn belong(t: &Obj, o: &Obj) {
    if let Some(b) = t.state::<Belongs>() {
        let mut all = b.0.borrow_mut();
        if !all.iter().any(|w| w.is(o)) {
            all.push(o.downgrade());
        }
    }
}

fn around(origin: &Value, m: Affine) -> Affine {
    let Value::Vec3([x, y, _]) = origin else { return m };
    let (x, y) = (f64::from(*x), f64::from(*y));
    Affine::translate(x, y).then_inner(m).then_inner(Affine::translate(-x, -y))
}

pub fn matrix(t: &Obj) -> Projection {
    if t.is_class(&TRANSLATE) {
        Affine::translate(t.num(translate::X), t.num(translate::Y))
    } else if t.is_class(&SCALE) {
        around(&t.get(scale::ORIGIN), Affine::scale(t.num(scale::X), t.num(scale::Y)))
    } else if t.is_class(&ROTATION) {
        let axis = if let Value::Vec3(v) = t.get(rotation::AXIS) { v.map(f64::from) } else { [0.0, 0.0, 1.0] };
        let origin = t.get(rotation::ORIGIN);
        let Value::Vec3([x, y, _]) = origin else { return Projection::default() };
        let (x, y) = (f64::from(x), f64::from(y));
        return Projection::from(Affine::translate(x, y))
            .then_inner(turn(t.num(rotation::ANGLE), axis, t.num(rotation::DISTANCE)))
            .then_inner(Affine::translate(-x, -y));
    } else if t.is_class(&SHEAR) {
        let by = |factor, angle| t.num(factor) + t.num(angle).to_radians().tan();
        let (x, y) = (by(shear::X_FACTOR, shear::X_ANGLE), by(shear::Y_FACTOR, shear::Y_ANGLE));
        around(&t.get(shear::ORIGIN), Affine([1.0, y, x, 1.0, 0.0, 0.0]))
    } else if let Value::Matrix(m) = t.get(matrix4x4::MATRIX) {
        let n = |i: usize| f64::from(m[i]);
        Affine([n(0), n(4), n(1), n(5), n(3), n(7)])
    } else {
        Affine::IDENTITY
    }
    .into()
}

fn turn(degrees: f64, [x, y, z]: [f64; 3], distance: f64) -> Projection {
    let len = (x * x + y * y + z * z).sqrt();
    if len == 0.0 {
        return Projection::default();
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (s, c) = degrees.to_radians().sin_cos();
    let k = 1.0 - c;
    // Rotated depth is the third row of the axis-angle matrix.
    // Qt uses w = 1 - depth / distance, with zero opting out.
    let inv = if distance == 0. { 0. } else { 1. / distance };
    Projection(
        [x * x * k + c, x * y * k + z * s, x * y * k - z * s, y * y * k + c, 0.0, 0.0],
        [(y * s - x * z * k) * inv, -(x * s + y * z * k) * inv, 1.],
    )
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register(
        "QtQuick",
        &[],
        &[
            ("Transform", &TRANSFORM),
            ("Translate", &TRANSLATE),
            ("Scale", &SCALE),
            ("Rotation", &ROTATION),
            ("Matrix4x4", &MATRIX),
            ("Shear", &SHEAR),
        ],
    );
}
