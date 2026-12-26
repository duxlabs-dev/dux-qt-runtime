//! `PathInterpolator`: a place on a path as properties.

use std::cell::Cell;
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, builtin::QT_OBJECT, class};

use crate::path;

class! {
    pub PATH_INTERPOLATOR "PathInterpolator": QT_OBJECT, mod interpolator {
        state: |_| Rc::new(Interpolator::default());
        props {
            PATH "path": Ty::Object("Path");
            PROGRESS "progress": Ty::Real;
            X "x": Ty::Real, flag::READONLY;
            Y "y": Ty::Real, flag::READONLY;
            ANGLE "angle": Ty::Real, flag::READONLY;
        }
    }
}

#[derive(Default)]
struct Interpolator(Cell<Option<u64>>);

impl Native for Interpolator {
    /// The place follows after the property's own signal.
    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let value = if slot == interpolator::PROGRESS { value.number().clamp(0.0, 1.0).into() } else { value };
        if o.get(slot).same(&value) {
            return None;
        }
        if slot == interpolator::PATH {
            self.follow(o, value.as_object());
        }
        o.set_quiet(slot, value);
        o.announce(slot);
        if o.is_complete() && matches!(slot, interpolator::PATH | interpolator::PROGRESS) {
            place(o);
        }
        None
    }

    fn complete(&self, o: &Obj) {
        place(o);
    }
}

impl Interpolator {
    fn follow(&self, o: &Obj, path: Option<Obj>) {
        if let (Some(id), Some(p)) = (self.0.take(), o.obj(interpolator::PATH)) {
            p.disconnect(id);
        }
        let w = o.downgrade();
        self.0.set(path.map(|p| {
            p.on(path::path::CHANGED, move |_, _| {
                if let Some(o) = w.upgrade() {
                    place(&o);
                }
            })
        }));
    }
}

fn place(o: &Obj) {
    let Some(p) = o.obj(interpolator::PATH) else { return };
    let s = path::sample(&p, o.num(interpolator::PROGRESS));
    o.set(interpolator::X, s.point.x);
    o.set(interpolator::Y, s.point.y);
    o.set(interpolator::ANGLE, s.angle);
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("PathInterpolator", &PATH_INTERPOLATOR)]);
}
