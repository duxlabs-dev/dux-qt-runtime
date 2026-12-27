use std::rc::Rc;

use dux_rune::text::Residency;
use dux_scene::{Affine, Clip, Cmd, DisplayList, Rect};
use rune_runtime::render::{Instance, Kind, SpatialNode};
use rune_runtime::runtime::paint::spatial::DrawChunk;

/// What Rune scrolls, row by row, to be drawn again wherever it is.
#[derive(Default)]
pub(super) struct Regions {
    scale: f64,
    all: Vec<Region>,
}

struct Region {
    id: u64,
    revision: u64,
    rows: Rows,
    list: Rc<DisplayList>,
}

/// What was painted, and each part of it that starts below the one before.
#[derive(Default)]
pub(super) struct Rows {
    instances: Vec<Instance>,
    all: Vec<Row>,
    scale: f64,
}

/// Counted from its own top, since Rune counts from elsewhere each time that rows come and go.
struct Row {
    range: std::ops::Range<usize>,
    paint: Rc<DisplayList>,
}

impl Regions {
    /// `None` where a region fades at its edges or Rune has no chunks.
    pub fn paint(
        &mut self,
        chunks: &[DrawChunk],
        instances: &[Instance],
        nodes: &[SpatialNode],
        scale: f64,
        residency: &Rc<Residency>,
        record: impl FnOnce(),
    ) -> Option<Cmd> {
        let node = |c: &DrawChunk| nodes.get(usize::from(c.spatial_id));
        let is_plain = |c| node(c).is_some_and(|n| n.meta & 0xff00 == 0 && n.fade == [0; 4]);
        if chunks.is_empty() || !chunks.iter().all(is_plain) {
            self.all.clear();
            return None;
        }
        if self.scale != scale {
            *self = Self { scale, all: Vec::new() };
        }
        let is_same = |(r, c): (&Region, &DrawChunk)| (r.id, r.revision) == (c.chunk_id, c.revision);
        if self.all.len() != chunks.len() || !self.all.iter().zip(chunks).all(is_same) {
            record();
            let mut old = std::mem::take(&mut self.all);
            self.all.extend(chunks.iter().map(|c| {
                let last = old.iter().position(|r| r.id == c.chunk_id).map(|at| old.swap_remove(at));
                match last {
                    Some(region) if region.revision == c.revision => region,
                    last => Region::new(last, c, &instances[c.range.clone()], scale, residency),
                }
            }));
        }
        let placed = self.all.iter().zip(chunks.iter().filter_map(node));
        let cmds = placed.flat_map(|(r, node)| r.at(node, scale)).collect();
        Some(Cmd::List(Rc::new(DisplayList { cmds })))
    }
}

/// The rows of a paint, as far as the last one had them.
pub(super) struct Cutter<'a> {
    last: Rows,
    next: usize,
    pub made: Rows,
    residency: &'a Rc<Residency>,
}

impl<'a> Cutter<'a> {
    pub fn new(last: Rows, scale: f64, residency: &'a Rc<Residency>) -> Self {
        let last = if last.scale == scale { last } else { Rows::default() };
        Self { last, next: 0, made: Rows { scale, ..Default::default() }, residency }
    }

    pub fn cut(&mut self, new: &[Instance]) -> Vec<Cmd> {
        let Self { last, next, made, residency } = self;
        let (scale, start) = (made.scale, made.instances.len());
        let mut cmds = Vec::new();
        for (range, [l, t, r, b]) in rows(new) {
            let top = t.floor();
            let is_open = new[range.clone()].iter().all(is_inside);
            made.instances.extend(new[range.clone()].iter().map(|i| {
                let mut i = i.with_spatial_id(0);
                i.translate(0., -top);
                Instance { clip: if is_open { OPEN } else { i.clip }, ..i }
            }));
            let range = start + range.start..start + range.end;
            let own = &made.instances[range.clone()];
            let is_same = |at: &usize| bytes(&last.instances[last.all[*at].range.clone()]) == bytes(own);
            let kept = (*next..last.all.len()).chain(0..*next).find(is_same).map(|at| {
                *next = at + 1;
                last.all[at].paint.clone()
            });
            let paint = kept.unwrap_or_else(|| {
                let [l, t, r, b] = [l, t - top, r, b - top].map(|v| f64::from(v) / scale);
                let area = Rect::new(l, t, r - l, b - t);
                let cmds = vec![dux_rune::render::fragment(area, scale, own, (*residency).clone())];
                Rc::new(DisplayList { cmds })
            });
            let transform = Affine::translate(0., f64::from(top) / scale);
            cmds.extend([Cmd::Save { transform, opacity: 1. }, Cmd::List(paint.clone()), Cmd::Restore]);
            made.all.push(Row { range, paint });
        }
        cmds
    }
}

const OPEN: [f32; 4] = [-16384., -16384., 16384., 16384.];

/// Its clip and what fades there don't touch it.
fn is_inside(i: &Instance) -> bool {
    let [l, t, r, b] = edges(i);
    let [x, y, u, v] = i.clip;
    let is_flat = match i.kind() {
        Some(Kind::Rect | Kind::Image) => true,
        Some(Kind::Glyph) => i.params[0] == 0.,
        _ => false,
    };
    is_flat && i.fade == [0; 4] && l >= x && t >= y && r <= u && b <= v
}

impl Region {
    fn new(last: Option<Self>, chunk: &DrawChunk, new: &[Instance], scale: f64, residency: &Rc<Residency>) -> Self {
        let mut cutter = Cutter::new(last.map(|r| r.rows).unwrap_or_default(), scale, residency);
        let list = Rc::new(DisplayList { cmds: cutter.cut(new) });
        Self { id: chunk.chunk_id, revision: chunk.revision, rows: cutter.made, list }
    }

    fn at(&self, node: &SpatialNode, scale: f64) -> [Cmd; 5] {
        let [x, y] = node.offset.map(|v| f64::from(v) / scale);
        let [l, t, r, b] = node.clip.map(|v| f64::from(v) / scale);
        [
            Cmd::PushClip(Clip { rect: Rect::new(l, t, r - l, b - t), radii: [0.; 4] }),
            Cmd::Save { transform: Affine::translate(x, y), opacity: node.opacity },
            Cmd::List(self.list.clone()),
            Cmd::Restore,
            Cmd::PopClip,
        ]
    }
}

fn bytes(all: &[Instance]) -> &[u8] {
    bytemuck::cast_slice(all)
}

/// Each starts below all that is in the one before.
fn rows(all: &[Instance]) -> impl Iterator<Item = (std::ops::Range<usize>, [f32; 4])> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let start = from;
        let mut area = edges(all.get(start)?);
        from += 1;
        while let Some(next) = all.get(from).map(edges).filter(|next| next[1] < area[3]) {
            let [l, t, r, b] = area;
            area = [l.min(next[0]), t.min(next[1]), r.max(next[2]), b.max(next[3])];
            from += 1;
        }
        Some((start..from, area))
    })
}

fn edges(i: &Instance) -> [f32; 4] {
    let [x, y, w, h] = i.rect;
    [x, y, x + w, y + h]
}
