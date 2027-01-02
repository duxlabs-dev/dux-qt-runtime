//! Where in an item something would answer the pointer, so that looking for what is under a point passes by the rest.
//! An item's stays until something in it moves, shows, hides or begins to answer, and then only that is looked at again.

use std::cell::Cell;
use std::rc::Rc;

use crate::projection::Projection;
use dux_engine::{Obj, WeakObj};
use dux_scene::{Point, Rect};
use smallvec::SmallVec;

use crate::item::{self, item as i, local_rect, parent_item, state};

pub(crate) struct Reach {
    /// In the item's own coordinates, with all in it. `None` when nothing answers.
    bounds: Option<Rect>,
    /// Of the item without its children.
    own: Option<Rect>,
    /// The children that something answers in, from the lowest to the topmost.
    children: Vec<Child>,
}

struct Child {
    item: WeakObj,
    /// Both from the parent's coordinates.
    bounds: Rect,
    inward: Projection,
}

/// What an item keeps of its own.
#[derive(Default)]
pub(crate) struct Kept {
    /// Nothing once the item itself changed. This stays, though, for the next: a view asks its rows all the time.
    reach: Option<Rc<Reach>>,
    /// Children that moved, or in which something did. Whatever is around the item has it among its own.
    stale: SmallVec<[WeakObj; 2]>,
    /// There are others, or in another order.
    reordered: bool,
}

impl Kept {
    /// Whether there was anything.
    pub(crate) fn clear(&mut self) -> bool {
        self.stale.clear();
        self.reordered = false;
        self.reach.take().is_some()
    }
}

/// Looking for more of them than these takes as long as starting over.
const STALE: usize = 16;
/// Of what isn't known by its rectangle.
const EVERYWHERE: Rect = Rect::new(-1e9, -1e9, 2e9, 2e9);
/// More than mapping back and forth gets wrong.
const SLACK: f64 = 1e-3;

thread_local! {
    static NOTHING: Rc<Reach> = Rc::new(Reach { bounds: None, own: None, children: Vec::new() });
    /// Counts what [`forget`] heard, for changes while one is made.
    static CHANGES: Cell<u64> = const { Cell::new(0) };
    /// What the last list was in. A view gets a new one with each row it makes.
    static SPARE: Cell<Vec<Child>> = const { Cell::new(Vec::new()) };
}

/// Something of the item itself changed that decides where it answers.
pub(crate) fn forget(o: &Obj) {
    let Some(s) = o.base_state::<item::ItemState>() else { return };
    CHANGES.set(CHANGES.get().wrapping_add(1));
    // Without one, those around it know.
    let was_kept = s.reach.borrow_mut().as_mut().is_some_and(|k| k.clear());
    if was_kept {
        spread(o);
    }
}

/// The item has other children, or in another order.
pub(crate) fn reordered(o: &Obj, s: &item::ItemState) {
    CHANGES.set(CHANGES.get().wrapping_add(1));
    if let Some(k) = s.reach.borrow_mut().as_mut()
        && k.reach.is_some()
    {
        k.reordered = true;
    } else {
        return;
    }
    spread(o);
}

/// The item is elsewhere in its parent, or it shows or hides.
pub(crate) fn moved(o: &Obj) {
    CHANGES.set(CHANGES.get().wrapping_add(1));
    spread(o);
}

/// The same for one that is in `parent`.
#[inline]
pub(crate) fn moved_in(parent: &Obj, state: &item::ItemState, o: &Obj) {
    CHANGES.set(CHANGES.get().wrapping_add(1));
    if spread_to(state, o) {
        spread(parent);
    }
}

/// Tells those around an item that it changed.
fn spread(o: &Obj) {
    let mut child = o.clone();
    while let Some(p) = parent_item(&child) {
        if !p.base_state::<item::ItemState>().is_some_and(|s| spread_to(s, &child)) {
            return;
        }
        child = p;
    }
}

/// Tells the item around `child`, whose state is `s`. Gives whether that is news for those around it.
fn spread_to(s: &item::ItemState, child: &Obj) -> bool {
    let mut kept = s.reach.borrow_mut();
    let Some(k) = kept.as_mut().filter(|k| k.reach.is_some()) else { return false };
    if k.stale.iter().any(|c| c.is(child)) {
        return false;
    }
    if k.stale.len() == STALE {
        k.clear();
    } else {
        k.stale.push(child.downgrade());
    }
    true
}

fn of(o: &Obj) -> Rc<Reach> {
    let s = state(o);
    if let Some(k) = &*s.reach.borrow()
        && let Some(reach) = &k.reach
        && k.stale.is_empty()
        && !k.reordered
    {
        return reach.clone();
    }
    let before = CHANGES.get();
    let mut kept = s.reach.take().unwrap_or_default();
    let made = refreshed(o, &mut kept).unwrap_or_else(|| make(o, of));
    kept.clear();
    // Reading a property may have run its binding, and that may have moved something.
    if CHANGES.get() == before {
        kept.reach = Some(made.clone());
        s.reach.replace(Some(kept));
    } else {
        // Those around it may have read it already.
        spread(o);
    }
    made
}

/// Looks only at the children that changed. `None` when that isn't enough.
fn refreshed(o: &Obj, k: &mut Kept) -> Option<Rc<Reach>> {
    let mut reach = k.reach.take()?;
    let mut changed = false;
    let mut reordered = k.reordered;
    if !reordered {
        for w in &k.stale {
            let at = reach.children.iter().position(|c| c.item.same(w));
            match (at, child(&w.upgrade()?, of)) {
                (None, None) => {}
                (Some(i), Some(new)) => {
                    let old = &reach.children[i];
                    if old.bounds != new.bounds || old.inward != new.inward {
                        Rc::get_mut(&mut reach)?.children[i] = new;
                        changed = true;
                    }
                }
                // It belongs between others, or it leaves them.
                _ => {
                    reordered = true;
                    break;
                }
            }
        }
    }
    if reordered {
        arrange(o, Rc::get_mut(&mut reach)?, &k.stale);
        changed = true;
    }
    if changed {
        let bounds = bounds(o, reach.own, &reach.children);
        if bounds.is_none() {
            return Some(NOTHING.with(Rc::clone));
        }
        Rc::get_mut(&mut reach)?.bounds = bounds;
    }
    Some(reach)
}

/// Makes the list anew of what is known of the children, but for those that are stale.
fn arrange(o: &Obj, reach: &mut Reach, stale: &[WeakObj]) {
    let mut list = SPARE.take();
    let mut old = std::mem::take(&mut reach.children);
    let mut next = 0;
    for c in item::paint_order(o) {
        let known = if stale.iter().any(|w| w.is(&c)) {
            None
        } else {
            // They mostly follow each other as they did.
            let (before, after) = old.split_at(next);
            let ahead = after.iter().position(|k| k.item.is(&c)).map(|i| next + i);
            ahead.or_else(|| before.iter().position(|k| k.item.is(&c)))
        };
        if let Some(i) = known {
            next = i + 1;
            let Child { item, bounds, inward } = &old[i];
            list.push(Child { item: item.clone(), bounds: *bounds, inward: *inward });
        } else {
            // New, or nothing in it answers.
            list.extend(child(&c, of));
        }
    }
    old.clear();
    if list.capacity() > 2 * list.len() + 8 {
        list.shrink_to_fit();
    }
    reach.children = list;
    SPARE.set(old);
}

fn make(o: &Obj, of: fn(&Obj) -> Rc<Reach>) -> Rc<Reach> {
    let own = own(o);
    let order = item::paint_order(o);
    let mut children = Vec::new();
    for c in &order {
        if let Some(c) = child(c, of) {
            if children.is_empty() {
                children.reserve_exact(order.len());
            }
            children.push(c);
        }
    }
    children.shrink_to_fit();
    let bounds = bounds(o, own, &children);
    if bounds.is_none() { NOTHING.with(Rc::clone) } else { Rc::new(Reach { bounds, own, children }) }
}

/// What a child is to its parent, if anything in it answers.
fn child(c: &Obj, of: fn(&Obj) -> Rc<Reach>) -> Option<Child> {
    if !c.flag(i::VISIBLE) {
        return None;
    }
    let inner = of(c).bounds?;
    let outward = item::to_parent(c);
    let inward = outward.inverse()?;
    let bounds = if inner == EVERYWHERE { EVERYWHERE } else { outward.map_rect(inner).inflate(SLACK) };
    Some(Child { item: c.downgrade(), bounds, inward })
}

fn bounds(o: &Obj, own: Option<Rect>, children: &[Child]) -> Option<Rect> {
    let all = own.into_iter().chain(children.iter().map(|c| c.bounds)).reduce(|a, b| a.union(b));
    if o.flag(i::CLIP) && !odd(o) { all.map(|b| b.intersect(local_rect(o))) } else { all }
}

/// Whether it may contain points outside of its rectangle.
fn odd(o: &Obj) -> bool {
    o.obj(i::CONTAINMENT_MASK).is_some() || item::is_odd(o)
}

fn own(o: &Obj) -> Option<Rect> {
    let station = state(o).station.get();
    let policy = o.num(i::FOCUS_POLICY) as u32 & (crate::focus::BY_CLICK | crate::focus::BY_WHEEL);
    if policy == 0 && !station.is_some_and(|s| s.answers()) {
        return None;
    }
    if odd(o) || station.is_some_and(|s| s.shields.get()) {
        return Some(EVERYWHERE);
    }
    let handlers = station.map(|s| s.handlers.borrow());
    let margins = handlers.iter().flat_map(|h| h.iter()).filter_map(|(h, f)| Some(f.margin(&h.upgrade()?)));
    Some(local_rect(o).inflate(margins.fold(0.0, f64::max)))
}

/// The children from the topmost down that may answer at a point, and those that `also` names, with the point for each.
pub(crate) fn below(o: &Obj, p: Point, also: impl Fn(&WeakObj) -> bool) -> impl Iterator<Item = (Obj, Point)> {
    let reach = of(o);
    let mut left = reach.children.len();
    std::iter::from_fn(move || {
        while left > 0 {
            left -= 1;
            let c = &reach.children[left];
            if (c.bounds.reaches(p) || also(&c.item))
                && let Some(item) = c.item.upgrade()
                && state(&item).culled.get() == 0
            {
                return Some((item, c.inward.map(p)));
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh(o: &Obj) -> Rc<Reach> {
        make(o, fresh)
    }

    fn assert_same(o: &Obj, after: &str) {
        let (kept, new) = (of(o), fresh(o));
        assert_eq!(kept.bounds, new.bounds, "{after}: {}", o.ty().name);
        assert_eq!(kept.children.len(), new.children.len(), "{after}: {}", o.ty().name);
        for (a, b) in kept.children.iter().zip(&new.children) {
            assert!(a.item.same(&b.item) && a.bounds == b.bounds && a.inward == b.inward, "{after}");
            assert_same(&a.item.upgrade().unwrap(), after);
        }
    }

    #[test]
    fn what_is_kept_follows_every_change() {
        let root = crate::fixture::create(
            r#"import QtQuick
            import QtQuick.Shapes
            Item {
                id: root
                width: 400; height: 400
                Item {
                    id: branch
                    width: 100; height: 100
                    Item { id: plain; width: 50; height: 50; Text { text: "nothing answers here" } }
                    Item { id: far; x: 900; MouseArea { id: area; width: 20; height: 20 } }
                    Item { id: tapped; width: 10; height: 10; TapHandler { id: tap } }
                    Shape { id: shape; width: 5; height: 5; containsMode: Shape.FillContains; HoverHandler {} }
                    MouseArea { id: extra; width: 3; height: 3 }
                }
                Item { id: other }
                TapHandler { id: spare; parent: null }
                Translate { id: shift }
                Rotation { id: turn }
                readonly property var steps: [
                    () => area.x = 30,
                    () => area.width = 60,
                    () => far.y = -500,
                    () => branch.scale = 0.5,
                    () => branch.rotation = 30,
                    () => branch.transformOrigin = Item.TopLeft,
                    () => far.transform = [shift, turn],
                    () => shift.x = 77,
                    () => turn.angle = 12,
                    () => tap.margin = 25,
                    () => far.z = -1,
                    () => far.visible = false,
                    () => area.x = 5,
                    () => far.visible = true,
                    () => branch.clip = true,
                    () => branch.width = 20,
                    () => branch.clip = false,
                    () => far.parent = other,
                    () => other.x = 9,
                    () => spare.parent = plain,
                    () => plain.x = 14,
                    () => plain.containmentMask = area,
                    () => plain.containmentMask = null,
                    () => tapped.scale = 0,
                    () => tapped.scale = 2,
                    () => { plain.x = 1; far.x = 1; tapped.x = 1; shape.x = 1; tapped.x = 2 },
                    () => { plain.x = 2; far.x = 2; tapped.x = 2; shape.x = 2; branch.x = 2; extra.x = 2 },
                    () => { tapped.x = 3; tapped.z = 3; shape.x = 4 },
                    () => { tapped.visible = false; tapped.x = 5; branch.y = 5 },
                    () => { extra.parent = root; extra.parent = branch; plain.x = 8 },
                    () => { extra.z = -2; shape.parent = other; far.y = 1 },
                    () => { shape.parent = branch; extra.z = 0; tapped.y = 2 },
                    () => { tapped.y = 6; tapped.visible = true },
                    () => { far.x = 7; far.width = 7; area.x = 7 },
                    () => area.destroy(),
                ]
                function step(n) { steps[n]() }
            }"#,
        );
        assert_same(&root, "at first");
        assert!(state(&root).reach.borrow().as_ref().is_some_and(|k| k.reach.is_some()));
        for n in 0..35 {
            root.engine().invoke(&root, "step", &[f64::from(n).into()]).unwrap().unwrap();
            assert_same(&root, &format!("after step {n}"));
        }
        crate::scene::set_shields(&item::children(&root)[1], true);
        assert_eq!(of(&root).bounds, Some(EVERYWHERE));
    }
}
