//! `SafeArea`: how far the edges of an item are from where nothing covers it.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, builtin::QT_OBJECT, class};
use dux_scene::{Affine, Rect};

use crate::item::{self, Change, is_item, item as i, parent_item};
use crate::scene;

class! {
    pub SAFE_AREA "SafeArea", mod safe_area {
        kind: Kind::Abstract("SafeArea can only be used via the attached property.");
        attached: ATTACHED;
    }
}

class! {
    ATTACHED "QQuickSafeArea": QT_OBJECT, mod attached {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Follow::default());
        props {
            MARGINS "margins": Ty::Group(&MARGINS), flag::READONLY | flag::FINAL;
            ADDITIONAL "additionalMargins": Ty::Group(&MARGINS), flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    MARGINS "QMarginsF": QT_OBJECT, mod margins {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Edges);
        props {
            LEFT "left": Ty::Real, flag::FINAL;
            TOP "top": Ty::Real, flag::FINAL;
            RIGHT "right": Ty::Real, flag::FINAL;
            BOTTOM "bottom": Ty::Real, flag::FINAL;
        }
    }
}

const EDGES: [Slot; 4] = [margins::LEFT, margins::TOP, margins::RIGHT, margins::BOTTOM];

struct Edges;

impl Native for Edges {
    fn renew(&mut self) -> bool {
        true
    }

    fn filter(&self, _: &Obj, _: Slot, value: Value) -> Option<Value> {
        Some(value.number().max(0.0).into())
    }

    fn adopted(&self, m: &Obj, a: &Obj) {
        if !is(m, a, attached::MARGINS) {
            return;
        }
        let areas = m.engine().provided_or(Areas::default);
        areas.0.borrow_mut().retain(|w| w.upgrade().is_some());
        areas.0.borrow_mut().push(a.downgrade());
        follow(a);
        for (slot, n) in EDGES.into_iter().zip(item_of(a).map_or([0.0; 4], |o| safe(&o))) {
            m.set_quiet(slot, n);
        }
    }

    fn changed(&self, m: &Obj, _: Slot, _: &Value) {
        let Some(a) = m.parent().filter(|a| is(m, a, attached::ADDITIONAL)) else { return };
        a.announce(attached::ADDITIONAL);
        let areas: Vec<WeakObj> = m.engine().provided_or(Areas::default).0.borrow().clone();
        areas.iter().filter_map(WeakObj::upgrade).for_each(|a| refresh(&a));
    }
}

fn is(m: &Obj, a: &Obj, slot: Slot) -> bool {
    a.has_group(slot) && a.group(slot).as_ref() == Some(m)
}

/// Those whose `margins` someone reads.
#[derive(Default)]
struct Areas(RefCell<Vec<WeakObj>>);

/// The item and those around it, whose places count.
#[derive(Default)]
struct Follow(RefCell<Vec<(WeakObj, u64)>>);

impl Native for Follow {
    dux_engine::renew!();

    fn leaving(&self, _: &Obj) {
        self.let_go();
    }
}

impl Follow {
    fn let_go(&self) {
        item::unwatch_all(self.0.take());
    }
}

fn follow(a: &Obj) {
    let f: &Follow = a.state().expect("only safe areas have margins");
    f.let_go();
    for o in std::iter::successors(item_of(a), parent_item) {
        let w = a.downgrade();
        let id = item::watch(&o, move |_, change| {
            let Some(a) = w.upgrade().filter(|a| !a.is_destroyed()) else { return };
            match change {
                Change::Parent => follow(&a),
                Change::Geometry(_) | Change::Transform => {}
                _ => return,
            }
            refresh(&a);
        });
        f.0.borrow_mut().push((o.downgrade(), id));
    }
}

/// The item it is attached to, or the one that fills the window.
fn item_of(a: &Obj) -> Option<Obj> {
    let to = a.parent()?;
    if is_item(&to) { Some(to) } else { Some(crate::window::scene_of(&to)?.content().clone()) }
}

fn refresh(a: &Obj) {
    let (Some(m), Some(o)) = (a.group(attached::MARGINS), item_of(a)) else { return };
    let now = safe(&o);
    if EDGES.iter().zip(now).all(|(slot, n)| m.num(*slot) == n) {
        return;
    }
    let all: Vec<(Slot, Value)> = EDGES.into_iter().zip(now).map(|(slot, n)| (slot, n.into())).collect();
    m.set_together(&all);
    a.announce(attached::MARGINS);
}

fn additional(o: &Obj) -> [f64; 4] {
    let group = o.attached_if(&ATTACHED).filter(|a| a.has_group(attached::ADDITIONAL));
    group.and_then(|a| a.group(attached::ADDITIONAL)).map_or([0.0; 4], |m| EDGES.map(|slot| m.num(slot)))
}

fn sum(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    std::array::from_fn(|n| a[n] + b[n])
}

fn safe(o: &Obj) -> [f64; 4] {
    let around = match parent_item(o) {
        Some(p) => inherited(o, &p),
        None => scene::of(o).and_then(|s| s.owner()).map_or([0.0; 4], |w| additional(&w)),
    };
    sum(around, additional(o))
}

/// What is left of the parent's margins in a child. An edge the parent has no margin at gets none, even if the child
/// reaches beyond it.
fn inherited(o: &Obj, p: &Obj) -> [f64; 4] {
    let around = safe(p);
    if around == [0.0; 4] {
        return around;
    }
    let [left, top, right, bottom] = around;
    let (w, h) = (p.num(i::WIDTH), p.num(i::HEIGHT));
    let Some(m) = item::to_parent(o).inverse() else { return [0.0; 4] };
    let free = Rect::new(left, top, w - left - right, h - top - bottom);
    // Margins that overlap leave a rectangle of negative size, which only stays one when it is just moved.
    let moved = m.0[..4] == Affine::IDENTITY.0[..4];
    let free = if moved { Rect::new(free.x + m.0[4], free.y + m.0[5], free.w, free.h) } else { m.map_rect(free) };
    let mine = [free.x, free.y, o.num(i::WIDTH) - free.right(), o.num(i::HEIGHT) - free.bottom()];
    std::array::from_fn(|n| if around[n] == 0.0 { 0.0 } else { mine[n].max(0.0) })
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("SafeArea", &SAFE_AREA)]);
}
