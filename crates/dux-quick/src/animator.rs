//! Animator tracks affect display lists only. The QML slot catches up
//! when the animation ends, including an explicit stop between frames.

use crate::{
    animation,
    item::{self, item as i},
};
use dux_engine::{Engine, Native, Obj, Slot, WeakObj, class};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

class! {
    SAMPLES "AnimatorSamples", mod samples {
        state: |_| Rc::new(Samples::default());
    }
}

#[derive(Default)]
struct Samples(RefCell<Vec<(Slot, u64, f64)>>);
impl Native for Samples {}

/// The current displayed value of an item property or shader uniform.
pub fn value(o: &Obj, slot: Slot) -> f64 {
    sample(o, slot).unwrap_or_else(|| o.num(slot))
}

pub(crate) fn sample(o: &Obj, slot: Slot) -> Option<f64> {
    let samples = o.attached_if(&SAMPLES)?;
    let s = samples.state::<Samples>().unwrap();
    s.0.borrow().iter().find(|(k, _, _)| *k == slot).map(|(_, _, v)| *v)
}

pub(crate) struct Render {
    target: WeakObj,
    slot: Slot,
    id: u64,
    active: Cell<bool>,
}

impl Render {
    pub fn new(o: &Obj, slot: Slot) -> Self {
        Self { target: o.downgrade(), slot, id: o.engine().next_id(), active: Cell::new(false) }
    }
    pub fn set(&self, o: &Obj, v: f64) {
        let samples = o.attached(&SAMPLES);
        {
            let mut list = samples.state::<Samples>().unwrap().0.borrow_mut();
            if let Some(current) = list.iter_mut().find(|(slot, _, _)| *slot == self.slot) {
                *current = (self.slot, self.id, v);
            } else {
                list.push((self.slot, self.id, v));
            }
        }
        self.active.set(true);
        self.invalidate(o);
    }
    fn invalidate(&self, o: &Obj) {
        if matches!(self.slot, i::X | i::Y | i::SCALE | i::ROTATION | i::OPACITY) {
            // The parent records the transform and opacity around the child's
            // list. A new sample leaves the child's own drawing intact.
            if item::parent_item(o).is_some() {
                item::placement(o);
            } else {
                item::restack(o);
            }
        } else {
            item::update(o);
        }
    }
    pub fn clear(&self, o: &Obj) -> Option<f64> {
        if !self.active.replace(false) {
            return None;
        }
        let samples = o.attached_if(&SAMPLES)?;
        let v = {
            let mut list = samples.state::<Samples>().unwrap().0.borrow_mut();
            let index = list.iter().position(|(_, id, _)| *id == self.id)?;
            list.swap_remove(index).2
        };
        self.invalidate(o);
        Some(v)
    }
}
impl Drop for Render {
    fn drop(&mut self) {
        if let Some(o) = self.target.upgrade()
            && let Some(v) = self.clear(&o)
        {
            o.set(self.slot, v);
        }
    }
}

#[derive(Default)]
struct Waiting(RefCell<Vec<(WeakObj, WeakObj)>>);
// Whether one ever waited.
thread_local!(static ANY: Cell<bool> = const { Cell::new(false) });

pub(crate) fn wait(anim: &Obj, source: Option<Obj>) -> bool {
    let Some(target) = anim.obj(animation::animator::TARGET).or(source) else { return false };
    if !item::is_item(&target) || item::has_root(&target) {
        return false;
    }
    let waiting = anim.engine().provided_or(Waiting::default);
    waiting.0.borrow_mut().push((anim.downgrade(), target.downgrade()));
    ANY.set(true);
    true
}

pub(crate) fn cancel_wait(anim: &Obj) {
    if let Some(w) = anim.engine().provided::<Waiting>() {
        w.0.borrow_mut().retain(|(a, _)| !a.is(anim));
    }
}

pub(crate) fn attached(e: &Engine) {
    if !ANY.get() {
        return;
    }
    let Some(waiting) = e.provided::<Waiting>() else { return };
    let mut ready = Vec::new();
    for (a, t) in waiting.0.take() {
        let (Some(anim), Some(target)) = (a.upgrade(), t.upgrade()) else { continue };
        if item::has_root(&target) {
            ready.push(anim);
        } else {
            waiting.0.borrow_mut().push((a, t));
        }
    }
    for o in ready {
        animation::ready(&o);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock, fixture};
    use std::time::{Duration, Instant};
    #[test]
    fn scale_and_opacity_samples_reuse_the_whole_child_tree() {
        let root = fixture::create("import QtQuick\nItem { Item { Rectangle { width: 10; height: 10 } } }");
        let popup = item::children(&root).remove(0);
        let mut frame = item::tree(&root);
        let cached = item::tree(&popup);
        let scale = Render::new(&popup, i::SCALE);
        let opacity = Render::new(&popup, i::OPACITY);
        for n in 1..=4 {
            let v = f64::from(n) / 5.;
            scale.set(&popup, v);
            opacity.set(&popup, v);
            let next = item::tree(&root);
            assert!(!Rc::ptr_eq(&frame, &next));
            assert!(matches!(&next.cmds[..], [dux_scene::Cmd::Child { transform, opacity, list }]
                if Rc::ptr_eq(list, &cached) && *opacity == v as f32 && *transform == dux_scene::Affine::scale(v,v)));
            assert_eq!(popup.num(i::SCALE), 1.);
            assert_eq!(popup.num(i::OPACITY), 1.);
            frame = next;
        }
        scale.clear(&popup);
        opacity.clear(&popup);
        assert!(Rc::ptr_eq(&item::tree(&popup), &cached));
    }

    #[test]
    fn only_drawing_sees_intermediate_values() {
        let o = fixture::create("import QtQuick\nItem { XAnimator on x { from: 10; to: 110; duration: 100 } }");
        assert!(!clock::active(o.engine()));
        item::set_root(&o, || {});
        assert!(clock::active(o.engine()));
        let start = Instant::now();
        clock::tick(o.engine(), start + Duration::from_millis(50));
        assert_eq!(o.num(i::X), 0.);
        assert!((60.0..110.0).contains(&value(&o, i::X)));
        clock::tick(o.engine(), start + Duration::from_millis(120));
        assert_eq!(o.num(i::X), 110.);
        assert!(!clock::active(o.engine()));
        o.destroy();
    }
}
