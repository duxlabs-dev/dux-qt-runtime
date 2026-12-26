// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_quick::item;
use dux_scene::Rect;
use geometry::region::*;
#[derive(Default)]
pub struct Region {
    watch: RefCell<Option<(dux_engine::WeakObj, u64)>>,
    corners: Cell<[bool; 4]>,
    members: RefCell<Vec<(dux_engine::WeakObj, u64)>>,
    notifying: Cell<bool>,
    visiting: Cell<bool>,
}
impl Region {
    fn disconnect(&self) {
        for (weak, id) in self.members.take() {
            weak.disconnect(id);
        }
    }

    fn listen(&self, o: &Obj) {
        self.disconnect();
        let mut members = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for child in values(o, &o.get(REGIONS)).iter().filter_map(Value::as_object) {
            if child == *o || child.parent().as_ref() == Some(o) || !seen.insert(child.id()) {
                continue;
            }
            let owner = o.downgrade();
            let id = child.on(CHANGED, move |_, _| {
                if let Some(owner) = owner.upgrade() {
                    changed(&owner);
                }
            });
            members.push((child.downgrade(), id));
        }
        self.members.replace(members);
    }

    fn unwatch(&self) {
        item::unwatch_all(self.watch.take());
    }
}

impl Native for Region {
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if (TL..=BR).contains(&s) {
            let mut a = self.corners.get();
            let was_set = std::mem::replace(&mut a[s - TL], true);
            self.corners.set(a);
            // An unset corner is stored as 0, so 0 would count as no change.
            if !was_set && v.as_number() == Some(o.stored_num(s)) {
                changed(o)
            }
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if !(TL..=BR).contains(&s) {
            return false;
        }
        let mut a = self.corners.get();
        a[s - TL] = false;
        self.corners.set(a);
        changed(o);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == ITEM {
            self.unwatch();
            if let Some(i) = o.obj(ITEM) {
                let w = o.downgrade();
                let id = item::watch(&i, move |_, _| {
                    if let Some(o) = w.upgrade() {
                        changed(&o)
                    }
                });
                self.watch.replace(Some((i.downgrade(), id)));
            }
        }
        if s == REGIONS {
            self.listen(o);
        }
        changed(o)
    }
    fn list_changed(&self, o: &Obj, _: Slot) {
        self.listen(o);
        changed(o)
    }
    fn leaving(&self, _: &Obj) {
        self.unwatch();
        self.disconnect();
    }
}
fn changed(o: &Obj) {
    let state = o.state::<Region>().unwrap();
    if state.notifying.replace(true) {
        return;
    }
    o.emit(CHANGED, &[]);
    if let Some(p) = o.parent()
        && p.is_class(&geometry::REGION)
    {
        changed(&p)
    }
    state.notifying.set(false);
}
pub fn rectangles(o: &Obj) -> Vec<Rect> {
    let state = o.state::<Region>().unwrap();
    if state.visiting.replace(true) {
        o.warn("cycle in Region.regions");
        return Vec::new();
    }
    let mut out = shape(o);
    for child in values(o, &o.get(REGIONS)).iter().filter_map(Value::as_object) {
        let other = rectangles(&child);
        match child.num(INTERSECTION) as i32 {
            1 => out = subtract(out, &other),
            2 => {
                out = out.iter().flat_map(|r| other.iter().map(|s| r.intersect(*s))).filter(|r| !r.is_empty()).collect()
            }
            3 => {
                let extra = subtract(other.clone(), &out);
                out = subtract(out, &other);
                out.extend(extra)
            }
            _ => out.extend(other),
        }
    }
    state.visiting.set(false);
    out
}
fn subtract(mut source: Vec<Rect>, cuts: &[Rect]) -> Vec<Rect> {
    for c in cuts {
        let mut next = Vec::new();
        for r in source {
            let v = r.intersect(*c);
            if v.is_empty() {
                next.push(r);
                continue;
            }
            next.extend(
                [
                    Rect { h: v.y - r.y, ..r },
                    Rect { y: v.bottom(), h: r.bottom() - v.bottom(), ..r },
                    Rect { x: r.x, w: v.x - r.x, ..v },
                    Rect { x: v.right(), w: r.right() - v.right(), ..v },
                ]
                .into_iter()
                .filter(|r| !r.is_empty()),
            )
        }
        source = next;
    }
    source
}
fn shape(o: &Obj) -> Vec<Rect> {
    let r = o
        .obj(ITEM)
        .map_or_else(
            || Rect { x: o.num(X), y: o.num(Y), w: o.num(WIDTH), h: o.num(HEIGHT) },
            |i| item::to_scene(&i).map_rect(item::local_rect(&i)),
        )
        .inflate(o.num(MARGIN));
    if r.is_empty() {
        return vec![];
    }
    let ellipse = o.num(SHAPE) == 1.;
    let overrides = o.state::<Region>().unwrap().corners.get();
    let corners =
        [TL, TR, BL, BR].map(|s| o.num(if overrides[s - TL] { s } else { RADIUS }).max(0.).min(r.w.min(r.h) * 0.5));
    if !ellipse && corners == [0.; 4] {
        return vec![r];
    }
    // AppKit accepts scanline rectangles. Coalesce the straight runs between corners.
    let rows = (r.h.ceil() as usize).clamp(1, 16384);
    let step = r.h / rows as f64;
    let mut out: Vec<Rect> = vec![];
    for i in 0..rows {
        let y = (i as f64 + 0.5) * step;
        let inset = |right: bool| {
            let radius = corners[usize::from(right) + if y > r.h / 2. { 2 } else { 0 }];
            let (rx, ry) = if ellipse { (r.w / 2., r.h / 2.) } else { (radius, radius) };
            let d = (ry - y.min(r.h - y)).max(0.);
            if d == 0. { 0. } else { (rx * (1. - (1. - (d / ry).powi(2)).sqrt())).round() }
        };
        let left = inset(false);
        let w = r.w - left - inset(true);
        if w <= 0. {
            continue;
        }
        if let Some(last) = out.last_mut()
            && last.x == r.x + left
            && last.w == w
        {
            last.h += step
        } else {
            out.push(Rect { x: r.x + left, y: r.y + i as f64 * step, w, h: step })
        }
    }
    out
}

#[test]
fn borrowed_mask_tracks_members() {
    let root = crate::tests::qml(
        r#"Scope {
        property bool attached: true
        property alias piece: area
        property alias mask: union
        Region { id: area; width: 32 }
        Region { id: union; regions: attached ? [area] : [] }
    }"#,
    );
    let area = root.get_named("piece").unwrap().as_object().unwrap();
    let mask = root.get_named("mask").unwrap().as_object().unwrap();
    let updates = Rc::new(Cell::new(0));
    let n = updates.clone();
    mask.on(CHANGED, move |_, _| n.set(n.get() + 1));
    area.set(HEIGHT, 16);
    assert_eq!(updates.get(), 1);
    assert_eq!(rectangles(&mask), [Rect::new(0., 0., 32., 16.)]);
    root.set(root.ty().slot(dux_engine::Atom::new("attached")).unwrap(), false);
    assert!(rectangles(&mask).is_empty());
    let last = updates.get();
    area.set(HEIGHT, 24);
    assert_eq!(updates.get(), last);
    root.destroy();
}
