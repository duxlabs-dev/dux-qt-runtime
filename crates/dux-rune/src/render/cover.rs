//! Leaves out what opaque boxes further up hide. Windows are boxes on boxes, each as large as the last.

use std::ops::Range;

use smallvec::SmallVec;

use super::batch::{Area, Drawn, Step, meet, size, union};
use super::flatten::Op;
use super::later::Shape;
use super::quad::Quad;

/// Pixels from which on a box is worth cutting others by, or a piece worth a draw of its own.
pub(super) const WORTH: f32 = 4096.0;
/// The most boxes that hide something at a time, and the most pieces that one is left in. They bound the work.
const BOXES: usize = 8;
const PIECES: usize = 6;

type Pieces = SmallVec<[Area; PIECES]>;

pub(super) fn holds(a: &Area, b: &Area) -> bool {
    a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3]
}

/// What `hole` leaves of `a`: above, below, left and right.
pub(super) fn around(a: Area, hole: Area) -> impl Iterator<Item = Area> {
    let (top, bottom) = (a[1].max(hole[1]), a[3].min(hole[3]));
    [[a[0], a[1], a[2], top], [a[0], bottom, a[2], a[3]], [a[0], top, hole[0], bottom], [hole[2], top, a[2], bottom]]
        .into_iter()
        .filter(|r| r[0] < r[2] && r[1] < r[3])
}

pub(super) fn meeting(a: Area, b: Area) -> Area {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

#[derive(Default)]
struct Cover(Vec<Area>);

impl Cover {
    fn hides(&self, a: &Area) -> bool {
        self.0.iter().any(|c| holds(c, a))
    }

    fn add(&mut self, mut a: Area) {
        // Rows that touch are as good as one box.
        while let Some(i) = self.0.iter().position(|b| {
            holds(&a, b) || holds(b, &a) || {
                let (column, row) = (a[0] == b[0] && a[2] == b[2], a[1] == b[1] && a[3] == b[3]);
                (column && a[1] <= b[3] && b[1] <= a[3]) || (row && a[0] <= b[2] && b[0] <= a[2])
            }
        }) {
            a = union(a, self.0.swap_remove(i));
        }
        self.0.push(a);
        if self.0.len() > BOXES {
            let least = (0..self.0.len()).min_by(|i, j| size(self.0[*i]).total_cmp(&size(self.0[*j])));
            self.0.swap_remove(least.unwrap_or(0));
        }
    }

    /// What is left to see of `a`, or `None` if that isn't worth a cut.
    fn cut(&self, a: Area) -> Option<Pieces> {
        if self.hides(&a) {
            return Some(Pieces::new());
        }
        if !self.0.iter().any(|c| size(meeting(a, *c)) >= WORTH) {
            return None;
        }
        let mut left = Pieces::from_iter([a]);
        for c in &self.0 {
            if left.iter().all(|a| size(meeting(*a, *c)) < WORTH) {
                continue;
            }
            let mut next = Pieces::new();
            for a in &left {
                if meet(a, c) { next.extend(around(*a, *c)) } else { next.push(*a) }
            }
            if next.len() <= PIECES {
                left = next;
            }
        }
        Some(left)
    }
}

/// The quads that are pictures of a video, which are known to be opaque.
pub(super) fn videos(op: &Op) -> Option<Range<usize>> {
    match op {
        Op::Quads { range, bind: Some(b), .. } if b.planes.is_some() => Some(range.start as usize..range.end as usize),
        _ => None,
    }
}

/// Takes what is hidden out of `steps`, which are in painter's order. `out` is scratch space.
pub(super) fn uncover(steps: &mut Vec<Step>, flat: &mut Drawn, out: &mut Vec<Step>) {
    let covers = |s: &Step| match &s.op {
        Op::Parked(p) => p.covers().next().is_some(),
        op => videos(op).is_some(),
    };
    if !(flat.fills.iter().any(|f| f.is_opaque() && size(f.area()) >= WORTH) || steps.iter().any(covers)) {
        return;
    }
    let mut cover = Cover::default();
    // From the top down.
    for mut step in steps.drain(..).rev() {
        if cover.hides(&step.area) {
            continue;
        }
        if let Op::Parked(p) = &step.op {
            p.covers().filter(|a| size(*a) >= WORTH).for_each(|a| cover.add(a));
        }
        if let Some(range) = videos(&step.op) {
            let hidden = flat.quads[range].iter().filter_map(Quad::hides);
            hidden.filter(|a| size(*a) >= WORTH).for_each(|a| cover.add(a));
        }
        let whole = step.op.range();
        let mut end = whole.end;
        let parts: &mut dyn Iterator<Item = u32> = match &step.op {
            Op::Fills { .. } => &mut whole.clone().rev(),
            Op::Rune { shape: Shape::Shadow, scissor: None, .. } => {
                let at = |v| flat.shadows.partition_point(|s| *s < v);
                &mut flat.shadows[at(whole.start)..at(whole.end)].iter().copied().rev()
            }
            _ => &mut std::iter::empty(),
        };
        for i in parts {
            let at = i as usize;
            let left = if let Op::Fills { .. } = &step.op {
                cover.cut(flat.fills[at].area())
            } else {
                let s = &flat.instances[at];
                // Its clip can cut it, unless that is a rounded one.
                let bounds = s.quad_bounds().filter(|_| s.fade == [0; 4]);
                let whole = |b: Area| [b[0].floor(), b[1].floor(), b[2].ceil(), b[3].ceil()];
                bounds.and_then(|b| cover.cut(meeting(whole(b), s.clip)))
            };
            let Some(left) = left else {
                if let Op::Fills { opaque: true, .. } = &step.op
                    && let area = flat.fills[at].area()
                    && size(area) >= WORTH
                {
                    cover.add(area);
                }
                continue;
            };
            let op = |range| match &step.op {
                Op::Fills { opaque, .. } => Op::Fills { range, opaque: *opaque },
                _ => Op::Rune { range, shape: Shape::Shadow, scissor: None },
            };
            if i + 1 < end {
                out.push(Step { op: op(i + 1..end), area: step.area });
            }
            end = i;
            let Some(area) = left.iter().copied().reduce(union) else { continue };
            let from = match &step.op {
                Op::Fills { opaque, .. } => {
                    let (fill, from) = (flat.fills[at], flat.fills.len());
                    flat.fills.extend(left.iter().filter_map(|a| fill.cut(*a)));
                    if *opaque {
                        left.iter().filter(|a| size(**a) >= WORTH).for_each(|a| cover.add(*a));
                    }
                    from..flat.fills.len()
                }
                _ => {
                    let (shadow, from) = (flat.instances[at], flat.instances.len());
                    flat.instances.extend(left.iter().map(|a| rune_paint::Instance { clip: *a, ..shadow }));
                    from..flat.instances.len()
                }
            };
            out.push(Step { op: op(from.start as u32..from.end as u32), area });
        }
        if end == whole.end {
            out.push(step);
        } else if end > whole.start {
            match &mut step.op {
                Op::Fills { range, .. } | Op::Rune { range, .. } => range.end = end,
                _ => {}
            }
            out.push(step);
        }
    }
    steps.extend(out.drain(..).rev());
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use crate::Offscreen;
    use crate::render::ExternalFrame;
    use crate::render::planes::{Depth, Planes, planes_of};
    use dux_scene::*;
    use rune_gpu as gpu;

    /// What is below a video isn't drawn, unless the video leaves something of it to see.
    #[test]
    fn a_video_hides_what_is_below() {
        let off = Offscreen::default();
        let side = 256.0;
        let whole = Rect::new(0.0, 0.0, side, side);
        off.with(|p| {
            let made = [(256, gpu::TextureFormat::R8Unorm), (128, gpu::TextureFormat::Rg8Unorm)]
                .map(|(n, f)| crate::render::memory::texture(&p.gpu.device, (n, n), f));
            let planes = planes_of(Depth::Eight, true, YuvMatrix::Bt709);
            p.set_planes(1, made.each_ref(), planes);
            let hdr = Some(Hdr { curve: HdrCurve::Pq, primaries: Primaries::Bt2020, peak: None });
            p.set_planes(3, made.each_ref(), Planes { hdr, ..planes });
        })
        .unwrap();
        let pixels = Pixels { width: 1, height: 1, rgba: vec![9, 9, 9, 255].into() }.into();
        off.set_external(2, Some(ExternalFrame::Pixels(pixels))).unwrap();
        let blended = |id, radius, tint| {
            let below = RectCmd {
                rect: whole,
                radii: [0.0; 4],
                fill: Paint::Solid(Color { r: 1.0, g: 0.0, b: 0.0, a: 0.5 }),
                border: 0.0,
                border_color: Color::BLACK,
                antialias: true,
            };
            let video = ImageCmd {
                source: TextureSource::External(id),
                src: Rect::new(0.0, 0.0, 1.0, 1.0),
                dst: whole,
                radii: [radius; 4],
                sampling: Sampling::default(),
                tint,
            };
            let list = Rc::new(DisplayList { cmds: vec![Cmd::from(below), Cmd::from(video)] });
            off.measure(&Frame { list, size: Size::new(side, side), clear: Color::WHITE }, 1.0).unwrap().shaded.blended
        };
        let hidden = blended(1, 0.0, Color::WHITE);
        let seen = hidden + (side * side) as u64;
        assert_eq!(blended(1, 0.0, Color { a: 0.5, ..Color::WHITE }), seen);
        assert_eq!(blended(1, 9.0, Color::WHITE), seen);
        assert_eq!([blended(3, 0.0, Color::WHITE), blended(3, 9.0, Color::WHITE)], [hidden, seen]);
        // Others may be seen through.
        assert_eq!(blended(2, 0.0, Color::WHITE), seen);
    }
}
