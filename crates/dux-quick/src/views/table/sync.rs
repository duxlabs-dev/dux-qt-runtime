//! Selection and linked axes. Neither side of a signal connection owns the other view.
use super::*;
use dux_engine::{Handler, Member};
#[derive(Default)]
pub(super) struct Connections(RefCell<Vec<(WeakObj, u64)>>);
impl Connections {
    pub fn clear(&self) {
        for (m, id) in self.0.take() {
            m.disconnect(id);
        }
    }
    fn listen(&self, o: &Obj, target: &Obj, name: &str, f: fn(&Obj)) {
        if let Some(signal) = target.ty().signal_named(name) {
            let weak = o.downgrade();
            let id = target.connect(
                signal,
                Handler::Native(Rc::new(move |_, _| {
                    if let Some(o) = weak.upgrade() {
                        f(&o)
                    }
                })),
            );
            self.0.borrow_mut().push((target.downgrade(), id));
        }
    }
    pub fn bind(&self, o: &Obj) {
        self.clear();
        if let Some(m) = o.obj(t::SELECTION) {
            if let Some(slot) = m.ty().slot(Atom::new("model"))
                && m.obj(slot) != o.obj(t::MODEL)
            {
                m.set(slot, o.get(t::MODEL))
            }
            self.listen(o, &m, "currentChanged", update);
            self.listen(o, &m, "selectionChanged", |o| state(o).adapter().notify());
        }
        update(o);
        if let Some(view) = o.obj(t::SYNC).filter(|p| p != o && p.is_class(&TABLE)) {
            for name in [
                "contentXChanged",
                "contentYChanged",
                "contentWidthChanged",
                "contentHeightChanged",
                "rowSpacingChanged",
                "columnSpacingChanged",
                "layoutChanged",
            ] {
                self.listen(o, &view, name, polish::request)
            }
        }
    }
}
pub fn update(o: &Obj) {
    let (c, r) =
        o.obj(t::SELECTION).and_then(|m| m.get_named("currentIndex")).map_or((-1, -1), |i| from_index(o, &[i]));
    o.set_together(&[(t::CURRENT_ROW, r.into()), (t::CURRENT_COLUMN, c.into())]);
    state(o).adapter().notify();
}
pub fn selected(o: &Obj, c: usize, r: usize) -> bool {
    let Some(m) = o.obj(t::SELECTION) else { return false };
    let Some(Member::Method(method)) = m.ty().member(Atom::new("isSelected")) else { return false };
    m.call_method(method, &[model_index(o, &[(r as i32).into(), (c as i32).into()])]).is_ok_and(|v| v.truthy())
}
pub fn parent(o: &Obj, d: usize) -> Option<Obj> {
    o.obj(t::SYNC).filter(|p| p != o && p.is_class(&TABLE) && (o.num(t::DIRECTION) as usize & (1 << d)) != 0)
}
pub fn pull(o: &Obj, d: usize, track: &mut Tracks) -> bool {
    let Some(p) = parent(o, d) else { return false };
    let s = state(&p);
    if s.tracks.borrow()[d].resolved.is_empty() && !s.busy.get() {
        layout(&p)
    }
    let n = track.count;
    *track = s.tracks.borrow()[d].clone();
    track.count = n;
    o.set([t::COL_GAP, t::ROW_GAP][d], track.gap);
    let axis = Axis::from(d);
    scroll::move_to(o, &state(o).track, axis, scroll::offset(&p, axis));
    true
}
