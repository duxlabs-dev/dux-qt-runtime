//! `BoundaryRule on x`: resistance for values beyond a range.

use super::*;
use crate::clock::{self, Subscription};
use boundary_rule as r;
use dux_engine::Ty;
use dux_engine::types::PropTy;

class! {
    pub BOUNDARY_RULE "BoundaryRule": QT_OBJECT, mod boundary_rule {
        state: |o| {
            o.set_quiet(boundary_rule::EASING, Value::Easing(Rc::new(out_quad())));
            Rc::new(Rule::default())
        };
        props {
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            MINIMUM "minimum": Ty::Real, flag::FINAL;
            MINIMUM_OVERSHOOT "minimumOvershoot": Ty::Real, flag::FINAL;
            // 1 according to the documentation, 0 in fact.
            MAXIMUM "maximum": Ty::Real, flag::FINAL;
            MAXIMUM_OVERSHOOT "maximumOvershoot": Ty::Real, flag::FINAL;
            SCALE "overshootScale": Ty::Real, flag::FINAL => Def::Num(0.5);
            CURRENT "currentOvershoot": Ty::Real, flag::READONLY | flag::FINAL;
            PEAK "peakOvershoot": Ty::Real, flag::READONLY | flag::FINAL;
            FILTER "overshootFilter": Ty::Enum("OvershootFilter"), flag::FINAL;
            EASING "easing": Ty::Easing, flag::FINAL;
            DURATION "returnDuration": Ty::Int, flag::FINAL => Def::Num(100.0);
        }
        signals { RETURNED "returnedToBounds"; }
        methods { "returnToBounds" => |o, _| Ok(Value::Bool(rule(o).go_back(o))); }
        enums { "OvershootFilter" { None = 0, Peak = 1 } }
    }
}

fn out_quad() -> dux_engine::value::Easing {
    dux_engine::value::Easing { kind: OUT_QUAD, ..Default::default() }
}

const OUT_QUAD: u32 = 2;

#[derive(Default)]
struct Rule {
    on: RefCell<Option<(WeakObj, Slot)>>,
    frames: RefCell<Option<Subscription>>,
}

fn rule(o: &Obj) -> &Rule {
    o.state().expect("a rule")
}

impl Native for Rule {
    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        Some(self)
    }
}

impl Interceptor for Rule {
    fn attach(&self, _: &Obj, target: &Obj, slot: Slot) {
        self.on.replace(Some((target.downgrade(), slot)));
    }

    fn intercept(&self, o: &Obj, target: &Obj, slot: Slot, value: &Value) -> bool {
        if !o.is_complete() || !target.is_complete() || !o.flag(r::ENABLED) {
            return false;
        }
        let v = value.number();
        if v.is_nan() && value.as_number().is_none() && !matches!(value, Value::String(_) | Value::Undefined) {
            o.warn("BoundaryRule doesn't work with non-numeric values");
            return true;
        }
        let (minimum, maximum) = (o.num(r::MINIMUM), o.num(r::MAXIMUM));
        let over = if v > maximum {
            v - maximum
        } else if v < minimum {
            v - minimum
        } else {
            settle(o);
            return false;
        };
        o.set(r::CURRENT, over);
        let peak = o.num(r::PEAK);
        if if over > 0.0 { over > peak } else { over < peak } {
            o.set(r::PEAK, over);
        }
        if o.num(r::FILTER) == 1.0 {
            let peak = o.num(r::PEAK);
            store(target, slot, resist(o, if peak == 0.0 { over } else { peak }));
        } else {
            store(target, slot, resist(o, over));
        }
        true
    }
}

/// How far a value that is `over` its bound gets.
fn resist(o: &Obj, over: f64) -> f64 {
    let (bound, room) = if over > 0.0 {
        (o.num(r::MAXIMUM), o.num(r::MAXIMUM_OVERSHOOT))
    } else {
        (o.num(r::MINIMUM), o.num(r::MINIMUM_OVERSHOOT))
    };
    if room <= 0.0 {
        return bound;
    }
    let part = (over.abs() * o.num(r::SCALE) / room).min(1.0);
    bound + (room * ease(o, part)).copysign(over)
}

fn ease(o: &Obj, t: f64) -> f64 {
    if let Value::Easing(e) = o.get(r::EASING) { job::ease(&e, t) } else { t }
}

fn settle(o: &Obj) {
    o.set(r::PEAK, 0.0);
    o.set(r::CURRENT, 0.0);
}

fn store(target: &Obj, slot: Slot, v: f64) {
    let whole = matches!(target.ty().props[slot].ty, PropTy::Native(Ty::Int | Ty::Enum(_)) | PropTy::QmlEnum);
    target.set(slot, if whole { v.round() } else { v });
}

impl Rule {
    fn target(&self) -> Option<(Obj, Slot)> {
        let on = self.on.borrow();
        let (target, slot) = on.as_ref()?;
        Some((target.upgrade()?, *slot))
    }

    fn go_back(&self, o: &Obj) -> bool {
        let Some((target, slot)) = self.target() else { return false };
        let over = o.num(r::CURRENT);
        if over == 0.0 {
            return false;
        }
        let bound = o.num(if over > 0.0 { r::MAXIMUM } else { r::MINIMUM });
        let took = o.num(r::DURATION);
        if took <= 0.0 {
            self.frames.take();
            settle(o);
            store(&target, slot, bound);
            o.emit(r::RETURNED, &[]);
            return true;
        }
        let from = target.num(slot);
        let (me, began) = (o.downgrade(), clock::now(o.engine()));
        let frames = clock::subscribe(o.engine(), move |now| {
            let Some(o) = me.upgrade() else { return };
            let Some((target, slot)) = rule(&o).target() else { return };
            let t = (now.saturating_duration_since(began).as_secs_f64() * 1000.0 / took).min(1.0);
            if t < 1.0 {
                // The way there, backwards.
                store(&target, slot, bound + (from - bound) * ease(&o, 1.0 - t));
                return;
            }
            rule(&o).frames.take();
            store(&target, slot, bound);
            settle(&o);
            o.emit(r::RETURNED, &[]);
        });
        self.frames.replace(Some(frames));
        true
    }
}
