use super::{Tree, paint, rune};
use std::rc::Rc;
use std::time::Instant;

use dux_rune::text::{Residency, RuneText};
use dux_scene::{Cmd, Rect, Size};
use rune::{Cx, El};
use rune_runtime::render::{Instance, Kind};
use rune_runtime_paint::runtime::paint::caches::PaintSlotExt;

/// Views without a state of their own, drawn together on one tree that none of them keeps.
pub struct Sheet<S: 'static> {
    tree: Tree<Page<S>>,
    look: (bool, bool),
}

struct Page<S: 'static> {
    views: Vec<Placed<S>>,
    view: fn(&S, &mut Cx<S>) -> El,
}

struct Placed<S> {
    state: S,
    size: Size,
    top: f64,
}

pub struct Ask<S> {
    pub state: S,
    pub size: Size,
    pub residency: Rc<Residency>,
}

pub struct Print {
    pub implicit: Size,
    pub paint: Cmd,
}

/// Whole pixels at the scales of Wayland, which are 120ths.
const STEP: f64 = 120.;
const MARGIN: f64 = 60.;
/// Glyphs further down don't fit the small quads.
const LOWEST: f64 = 12000.;

fn page<S: 'static>(page: &Page<S>, cx: &mut Cx<Page<S>>) -> El {
    page.views.iter().fold(rune::el(), |all, v| {
        let (w, h) = (v.size.w as f32, v.size.h as f32);
        let mut inner = cx.retype();
        inner.set_window_size((w, h));
        let root = (page.view)(&v.state, &mut inner);
        cx.absorb(inner);
        all.child(root.absolute(0., v.top as f32).size(w, h))
    })
}

impl<S: 'static> Sheet<S> {
    pub fn new(resources: Rc<RuneText>, view: fn(&S, &mut Cx<S>) -> El) -> Self {
        let tree = Tree::new(resources, Page { views: Vec::new(), view }, page::<S>, false, || {});
        Self { tree, look: (false, false) }
    }

    /// How many of the views fit one [`Self::print`].
    pub fn fitting(sizes: impl IntoIterator<Item = Size>, scale: f64) -> usize {
        let step = scale * STEP;
        let is_whole = (step - step.round()).abs() < 1e-6;
        let tops = sizes.into_iter().scan(0., |top, size| {
            let bottom = *top + size.h;
            Some((std::mem::replace(top, below(*top, size)), bottom))
        });
        tops.take_while(|(top, bottom)| *top == 0. || (is_whole && bottom * scale <= LOWEST)).count()
    }

    /// `None` where the views need a tree each. Gives the states back.
    pub fn print(
        &mut self,
        now: Instant,
        asks: Vec<Ask<S>>,
        look: (bool, bool),
        scale: f64,
    ) -> (Vec<S>, Option<Vec<Print>>) {
        let mut top = 0.;
        let (mut views, mut kept) = (Vec::with_capacity(asks.len()), Vec::with_capacity(asks.len()));
        for Ask { state, size, residency } in asks {
            views.push(Placed { state, size, top });
            kept.push((residency, size, top));
            top = below(top, size);
        }
        let room = views.iter().fold(Size::default(), |all, v| Size::new(all.w.max(v.size.w), v.top + v.size.h));
        if std::mem::replace(&mut self.look, look) != look {
            self.tree.appearance(look.0, look.1);
        }
        self.tree.update(|page, tx| {
            tx.instant();
            page.views = views;
        });
        let stale = kept.iter().fold(false, |any, (r, ..)| any | r.take_stale());
        let prints = self.tree.run(now, room, scale, stale, |rt, is_moving, _| {
            if is_moving || super::next_wake(rt).is_some() {
                return None;
            }
            let images = rt.paint.keep.get().map_or(&[][..], |cache| &cache.images[..]);
            let mut roots = rt.tree.root_slot().and_then(|root| rt.tree.first_child(root));
            let all = paint::positioned(rt.instances(), rt.spatial_nodes(), rt.fade_stops()).ok()?;
            let mut parts = apart(&all, &kept, scale)?;
            let mut out = Vec::with_capacity(kept.len());
            for ((residency, size, _), part) in kept.iter().zip(&mut parts) {
                let root = roots?;
                roots = rt.tree.next_sibling(root);
                let child = rt.tree.first_child(root);
                let (w, h) = child.map(|s| rt.node_size(rt.tree.node(s))).unwrap_or_default();
                residency.record(part, images);
                let bounds = Rect::new(0., 0., size.w, size.h);
                let whole = |all: &[Instance]| vec![dux_rune::render::fragment(bounds, scale, all, residency.clone())];
                let (paint, slots) = paint::split(std::mem::take(part).into(), scale, 0, whole).ok()?;
                if !slots.is_empty() {
                    return None;
                }
                out.push(Print { implicit: Size::new(w.into(), h.into()), paint });
            }
            Some(out)
        });
        let states = self.tree.drain(|page| std::mem::take(&mut page.views)).into_iter().map(|v| v.state).collect();
        (states, prints)
    }

    pub fn accessibility(&self) -> rune::rune_a11y::TreeUpdate {
        self.tree.core().accessibility_tree()
    }
}

fn below(top: f64, size: Size) -> f64 {
    ((top + size.h + 2. * MARGIN) / STEP).ceil() * STEP
}

/// The instances of each view, as if that were alone.
fn apart(all: &[Instance], views: &[(Rc<Residency>, Size, f64)], scale: f64) -> Option<Vec<Vec<Instance>>> {
    if views.len() == 1 {
        return Some(vec![all.to_vec()]);
    }
    let mut parts = vec![Vec::new(); views.len()];
    for i in all {
        let kind = i.kind()?;
        if !matches!(kind, Kind::Rect | Kind::Glyph | Kind::Shadow | Kind::Image | Kind::Gradient | Kind::Dashed) {
            return None;
        }
        let [_, y, _, h] = i.rect.map(|v| f64::from(v) / scale);
        let at = views.partition_point(|v| v.2 - MARGIN <= y).checked_sub(1)?;
        let (_, size, top) = &views[at];
        if y + h > top + size.h + MARGIN {
            return None;
        }
        let mut i = *i;
        i.translate(0., -(top * scale).round() as f32);
        parts[at].push(i);
    }
    Some(parts)
}
