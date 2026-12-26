use super::*;
use crate::{
    item::{self, item as i},
    motion,
    svgpath::Sample,
};
use dux_engine::value::Easing;
use dux_scene::Point;

class! {
    pub PATH_ANIMATION "PathAnimation": ANIMATION, mod route {
        state: |_| Rc::new(EndRotation::default());
        props {
            DURATION "duration": Ty::Int => Def::Num(250.);
            EASING "easing": Ty::Easing;
            PATH "path": Ty::Object("Path");
            TARGET "target": Ty::Object("Item");
            ORIENTATION "orientation": Ty::Enum("Orientation");
            ANCHOR "anchorPoint": Ty::Point;
            ENTRY "orientationEntryDuration": Ty::Int;
            EXIT "orientationExitDuration": Ty::Int;
            END_ROTATION "endRotation": Ty::Real;
        }
        enums { "Orientation" { Fixed = 0, RightFirst = 1, LeftFirst = 2, BottomFirst = 3, TopFirst = 4 } }
    }
}
#[derive(Default)]
struct EndRotation(Cell<bool>);
impl Native for EndRotation {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == route::END_ROTATION {
            self.0.set(true);
        }
        Some(v)
    }
}

pub(super) struct Run {
    pub duration: u32,
    target: WeakObj,
    sample: Box<dyn Fn(f64) -> Sample>,
    easing: Rc<Easing>,
    anchor: Point,
    reverse: bool,
    offset: Option<f64>,
    entry: f64,
    exit: f64,
    start: f64,
    end: Option<f64>,
}
impl Run {
    pub fn new(o: &Obj, changes: &mut [Change], fallback: Option<&Obj>, reverse: bool) -> Option<Self> {
        let path = o.obj(route::PATH)?;
        let target = o.obj(route::TARGET).or_else(|| fallback.cloned()).or_else(|| {
            changes.iter().find(|c| item::is_item(&c.target) && matches!(c.slot, i::X | i::Y)).map(|c| c.target.clone())
        })?;
        let Value::Point(anchor) = o.get(route::ANCHOR) else { return None };
        let Value::Easing(easing) = o.get(route::EASING) else { return None };
        let mut start = Point::new(target.num(i::X) + anchor.x, target.num(i::Y) + anchor.y);
        for c in changes.iter_mut().filter(|c| c.target == target && matches!(c.slot, i::X | i::Y)) {
            c.used = true;
            if reverse {
                if c.slot == i::X { start.x = c.to.number() + anchor.x } else { start.y = c.to.number() + anchor.y }
            }
        }
        let offset = match o.num(route::ORIENTATION) as i32 {
            1 => Some(0.),
            2 => Some(180.),
            3 => Some(270.),
            4 => Some(90.),
            _ => None,
        };
        Some(Self {
            duration: o.num(route::DURATION) as u32,
            target: target.downgrade(),
            sample: Box::new(crate::path::for_animation(&path, start)),
            easing,
            anchor,
            reverse,
            offset,
            entry: o.num(route::ENTRY),
            exit: o.num(route::EXIT),
            start: target.num(i::ROTATION),
            end: o.state::<EndRotation>().unwrap().0.get().then(|| o.num(route::END_ROTATION)),
        })
    }
    pub fn sample(&self, elapsed: u32) {
        let Some(o) = self.target.upgrade() else { return };
        let time = if self.reverse { self.duration - elapsed } else { elapsed };
        let t = if self.duration == 0 { 1. } else { job::ease(&self.easing, time as f64 / self.duration as f64) };
        let Sample { point, angle } = (self.sample)(t);
        let x = (i::X, (point.x - self.anchor.x).into());
        let y = (i::Y, (point.y - self.anchor.y).into());
        if let Some(offset) = self.offset {
            // Qt measures the tangent counterclockwise, then negates it.
            let mut rotation = offset - (-angle).rem_euclid(360.);
            let remaining = (self.duration - time) as f64;
            if (time as f64) < self.entry {
                rotation = motion::number(self.start, rotation, time as f64 / self.entry);
            }
            if let Some(end) = self.end {
                if remaining == 0. {
                    rotation = end
                } else if remaining < self.exit {
                    rotation = motion::number(end, rotation, remaining / self.exit);
                }
            }
            o.set_together(&[x, y, (i::ROTATION, rotation.into())]);
        } else {
            o.set_together(&[x, y]);
        }
    }
}
