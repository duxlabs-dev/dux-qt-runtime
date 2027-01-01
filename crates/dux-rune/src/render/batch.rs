//! Puts what draws with the same state together, as long as nothing in between lies over or under it.
//!
//! A window alternates between boxes and text all the time, and each change of pipeline costs more than what is drawn.

use std::ops::Range;

use rune_paint::Instance;

use super::cover::meeting;
use super::flatten::Op;
use super::quad::{Fill, Glyph, Quad};

/// What an op may touch, in device pixels: left, top, right, bottom.
pub(crate) type Area = [f32; 4];

pub(crate) struct Step {
    pub op: Op,
    pub area: Area,
}

impl Step {
    /// The same again, for what isn't of this paint alone.
    pub fn again(&self) -> Option<Self> {
        let op = match &self.op {
            Op::Kept(r) => Op::Kept(r.again()),
            op => op.some(op.range())?,
        };
        Some(Self { op, area: self.area })
    }
}

/// How far back to look for a batch to join, and how many steps one takes. They bound what a step costs.
const BACK: usize = 8;
const STEPS: usize = 256;
/// Boxes to pass over at a time.
const NEAR: usize = 16;
/// Pairs of things to look at before two steps count as meeting because the boxes around them do.
const PAIRS: usize = 256;

pub(crate) fn union(a: Area, b: Area) -> Area {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

pub(crate) fn size(a: Area) -> f32 {
    (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0)
}

/// Pixels between two things that nothing much fits into, as between two lines of text.
const HOLE: f32 = 4096.0;

/// Adds to the last step where that draws the same, and leaves no great hole that others could lie in.
pub(crate) fn push(steps: &mut Vec<Step>, step: Step) {
    let Step { op, area } = step;
    if let Some(last) = steps.last_mut()
        && last.op.joins(&op)
        && let more = op.range()
        && let Op::Fills { range, .. } | Op::Rune { range, .. } | Op::Quads { range, .. } | Op::Glyphs { range, .. } =
            &mut last.op
        && range.end == more.start
        && let both = size(last.area) + size(area)
        && size(union(last.area, area)) <= (1.5 * both).max(both + HOLE)
    {
        range.end = more.end;
        last.op.adopt(op);
        last.area = union(last.area, area);
        return;
    }
    steps.push(Step { op, area });
}

pub(super) fn meet(a: &Area, b: &Area) -> bool {
    (a[0] < b[2]) & (b[0] < a[2]) & (a[1] < b[3]) & (b[1] < a[3])
}

struct Batch {
    op: Op,
    whole: Area,
    areas: Vec<Area>,
    /// What each of them is around.
    of: Vec<Range<u32>>,
    /// The box around each [`NEAR`] of them. What comes in a row mostly lies together.
    around: Vec<Area>,
    ranges: Vec<Range<u32>>,
}

impl Batch {
    fn meets(&self, step: &Step, from: &Drawn) -> bool {
        let a = &step.area;
        meet(&self.whole, a)
            && self.around.iter().zip(self.areas.chunks(NEAR)).enumerate().any(|(n, (around, areas))| {
                meet(around, a)
                    && areas.iter().fold(false, |met, b| met | meet(a, b))
                    && areas
                        .iter()
                        .zip(&self.of[n * NEAR..])
                        .any(|(b, of)| meet(a, b) && self.touches(b, of, step, from))
            })
    }

    /// Whether some of `of`, which `b` is around, meets some of the step. Both may be grids with room in between.
    fn touches(&self, b: &Area, of: &Range<u32>, step: &Step, from: &Drawn) -> bool {
        let range = step.op.range();
        let pairs = of.len() * range.len();
        if !(2..=PAIRS).contains(&pairs) {
            return true;
        }
        let near = |op: &Op, i: u32, other: &Area| from.area(op, i as usize).filter(|a| meet(a, other));
        range.filter_map(|i| near(&step.op, i, b)).any(|a| of.clone().any(|i| near(&self.op, i, &a).is_some()))
    }

    fn add(&mut self, a: Area, of: Range<u32>) {
        match self.around.last_mut() {
            Some(last) if !self.areas.len().is_multiple_of(NEAR) => *last = union(*last, a),
            _ => self.around.push(a),
        }
        self.areas.push(a);
        self.of.push(of);
    }
}

impl Drawn {
    /// What one of the things in the range of `op` may touch.
    pub fn area(&self, op: &Op, at: usize) -> Option<Area> {
        Some(match op {
            Op::Fills { .. } => self.fills[at].area(),
            Op::Rune { .. } => {
                let i = &self.instances[at];
                meeting(i.quad_bounds()?, i.clip)
            }
            Op::Quads { .. } => meeting(self.quads[at].area(), self.quads[at].clip),
            Op::Glyphs { .. } => self.glyphs[at].rect.map(f32::from),
            _ => return None,
        })
    }

    pub fn len(&self) -> usize {
        self.fills.len() + self.instances.len() + self.quads.len() + self.glyphs.len()
    }

    pub fn clear(&mut self) {
        self.fills.clear();
        self.shadows.clear();
        self.instances.clear();
        self.quads.clear();
        self.glyphs.clear();
    }

    /// Gives back the memory of a large frame.
    pub fn release(&mut self) {
        shrink(&mut self.fills);
        shrink(&mut self.shadows);
        shrink(&mut self.instances);
        shrink(&mut self.quads);
        shrink(&mut self.glyphs);
    }
}

/// Gives back what an empty vector, or one that is only scratch space, has room for.
pub(super) fn shrink<T>(all: &mut Vec<T>) {
    if all.capacity() * size_of::<T>() > SMALL {
        *all = Vec::new();
    }
}

/// Bytes that aren't worth allocating again.
const SMALL: usize = 32 << 10;

/// The batches of a pass, kept for their allocations.
#[derive(Default)]
pub(crate) struct Batches {
    list: Vec<Batch>,
    spare: Vec<(Vec<Area>, Vec<Range<u32>>, Vec<Area>, Vec<Range<u32>>)>,
}

/// What the ranges of ops are of.
#[derive(Clone, Default)]
pub(crate) struct Drawn {
    pub fills: Vec<Fill>,
    pub instances: Vec<Instance>,
    /// Which of the instances are shadows.
    pub shadows: Vec<u32>,
    pub quads: Vec<Quad>,
    pub glyphs: Vec<Glyph>,
}

impl Batches {
    pub fn release(&mut self) {
        shrink(&mut self.list);
        self.spare.retain(|(areas, _, _, ranges)| areas.capacity() + ranges.capacity() < SMALL / size_of::<Area>());
    }

    pub fn rest(&mut self) {
        *self = Self::default();
    }

    #[cfg(test)]
    pub fn spares(&self) -> usize {
        self.spare.len()
    }

    fn add(&mut self, step: Step, from: &Drawn) {
        let mut to = None;
        for (i, b) in self.list.iter().enumerate().rev().take(BACK) {
            if b.ranges.len() < STEPS && b.op.joins(&step.op) {
                to = Some(i);
                break;
            }
            if b.meets(&step, from) {
                break;
            }
        }
        let range = step.op.range();
        if let Some(b) = to.map(|i| &mut self.list[i]) {
            b.op.adopt(step.op);
            b.whole = union(b.whole, step.area);
            b.add(step.area, range.clone());
            match b.ranges.last_mut() {
                Some(r) if r.end == range.start => r.end = range.end,
                _ => b.ranges.push(range),
            }
            return;
        }
        let (areas, of, around, mut ranges) = self.spare.pop().unwrap_or_default();
        ranges.push(range.clone());
        let mut b = Batch { op: step.op, whole: step.area, areas, of, around, ranges };
        b.add(step.area, range);
        self.list.push(b);
    }

    /// Orders `steps` and what they draw of `from`.
    pub fn order(&mut self, steps: impl Iterator<Item = Step>, from: &Drawn, out: &mut Drawn, ops: &mut Vec<Step>) {
        steps.for_each(|s| self.add(s, from));
        for mut b in self.list.drain(..) {
            match &mut b.op {
                Op::Fills { range, .. } => *range = gather(&b.ranges, &from.fills, &mut out.fills),
                Op::Rune { range, .. } => *range = gather(&b.ranges, &from.instances, &mut out.instances),
                Op::Quads { range, .. } => *range = gather(&b.ranges, &from.quads, &mut out.quads),
                Op::Glyphs { range, .. } => *range = gather(&b.ranges, &from.glyphs, &mut out.glyphs),
                Op::Shader { .. }
                | Op::Effect { .. }
                | Op::Down { .. }
                | Op::Kept(_)
                | Op::Parked(_)
                | Op::Shows(_) => {}
            }
            ops.push(Step { op: b.op, area: b.whole });
            b.areas.clear();
            b.of.clear();
            b.around.clear();
            b.ranges.clear();
            self.spare.push((b.areas, b.of, b.around, b.ranges));
        }
    }
}

fn gather<T: Copy>(ranges: &[Range<u32>], from: &[T], to: &mut Vec<T>) -> Range<u32> {
    let start = to.len() as u32;
    for r in ranges {
        to.extend_from_slice(&from[r.start as usize..r.end as usize]);
    }
    start..to.len() as u32
}

#[cfg(test)]
mod tests {
    use bytemuck::Zeroable;

    use super::super::later::Shape;
    use super::*;

    #[test]
    fn a_large_frame_is_given_back() {
        let mut from = Drawn { shadows: vec![0; SMALL], ..Drawn::default() };
        from.clear();
        from.release();
        assert_eq!(from.shadows.capacity(), 0);
    }

    /// Boxes of `r`une's and `g`lyphs, one after the other. Gives the order they are drawn in, a batch to a word.
    fn order(steps: &[(char, Area)]) -> String {
        let n = 0..steps.len();
        let from = Drawn {
            instances: n.clone().map(|i| Instance { params: [i as f32; 4], ..Instance::zeroed() }).collect(),
            glyphs: n.map(|i| Glyph { clip: i as u32, ..Glyph::zeroed() }).collect(),
            ..Drawn::default()
        };
        let steps = steps.iter().enumerate().map(|(i, (kind, area))| {
            let range = i as u32..i as u32 + 1;
            let op = if *kind == 'g' {
                Op::Glyphs { range, page: None }
            } else {
                Op::Rune { range, shape: Shape::Plain, scissor: None }
            };
            Step { op, area: *area }
        });
        let (mut out, mut ops) = (Drawn::default(), Vec::new());
        Batches::default().order(steps, &from, &mut out, &mut ops);
        let name = |op: &Op| {
            let r = op.range();
            let r = r.start as usize..r.end as usize;
            let marks = match op {
                Op::Glyphs { .. } => out.glyphs[r].iter().map(|q| q.clip.to_string()).collect::<Vec<_>>(),
                _ => out.instances[r].iter().map(|q| q.params[0].to_string()).collect::<Vec<_>>(),
            };
            marks.join(",")
        };
        ops.iter().map(|s| name(&s.op)).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn what_lies_apart_is_drawn_together() {
        let row = |y: f32| [0.0, y, 100.0, y + 20.0];
        let rows = [('r', row(0.0)), ('g', row(0.0)), ('r', row(20.0)), ('g', row(20.0)), ('r', row(40.0))];
        assert_eq!(order(&rows), "0,2,4 1,3");
    }

    #[test]
    fn what_lies_over_something_stays_over_it() {
        let (a, b) = ([0.0, 0.0, 50.0, 50.0], [60.0, 0.0, 90.0, 50.0]);
        let across = [40.0, 0.0, 70.0, 50.0];
        assert_eq!(order(&[('r', a), ('g', a), ('r', across), ('g', b)]), "0 1 2 3");
        assert_eq!(order(&[('r', a), ('g', a), ('r', b), ('g', across)]), "0,2 1,3");
        assert_eq!(order(&[('r', a), ('g', b), ('r', b), ('g', a), ('r', a)]), "0 1,3 2,4");
    }

    /// Boxes of Rune's in two rows, a plain one in the gap between them, and one that may lie over some.
    #[test]
    fn a_box_in_a_gap_of_others_is_not_over_them() {
        let at = |x: f32, y: f32| Instance { rect: [x, y, 10.0, 10.0], ..boxed() };
        let instances = vec![at(0.0, 0.0), at(40.0, 0.0), at(0.0, 40.0), at(40.0, 40.0), at(80.0, 0.0)];
        let batches = |plain: Area| {
            let fills =
                vec![Fill::new([200.0, 0.0, 210.0, 10.0], [65535; 4], WIDE), Fill::new(plain, [65535; 4], WIDE)];
            let fills = fills.into_iter().map(|f| f.expect("in sight")).collect();
            let from = Drawn { fills, instances: instances.clone(), ..Drawn::default() };
            let fill = |i: u32, area| Step { op: Op::Fills { range: i..i + 1, opaque: true }, area };
            let rune = |range, area| Step { op: Op::Rune { range, shape: Shape::Plain, scissor: None }, area };
            let steps = vec![
                fill(0, [200.0, 0.0, 210.0, 10.0]),
                rune(0..4, [-1.0, -1.0, 51.0, 51.0]),
                fill(1, plain),
                rune(4..5, [79.0, -1.0, 91.0, 11.0]),
            ];
            let (mut out, mut ops) = (Drawn::default(), Vec::new());
            Batches::default().order(steps.into_iter(), &from, &mut out, &mut ops);
            ops.len()
        };
        assert_eq!(batches([20.0, 20.0, 30.0, 30.0]), 2);
        assert_eq!(batches([20.0, 20.0, 45.0, 45.0]), 3);
    }

    const WIDE: Area = [0.0, 0.0, 1000.0, 1000.0];

    fn boxed() -> Instance {
        Instance { params: [0.0, rune_paint::KIND_RECT, 0.0, 1.0], clip: WIDE, ..Instance::zeroed() }
    }

    #[test]
    fn whatever_the_steps_overlaps_keep_their_order() {
        let mut dice = crate::render::tests::Dice(7);
        let mut next = |n: u32| dice.below(n);
        for size in [5, 20, 60] {
            let steps: Vec<_> = (0..700)
                .map(|_| {
                    let (x, y) = (next(200) as f32, next(200) as f32);
                    (
                        if next(2) == 0 { 'r' } else { 'g' },
                        [x, y, x + 1.0 + next(size) as f32, y + 1.0 + next(9) as f32],
                    )
                })
                .collect();
            let drawn = order(&steps);
            let mut place = vec![usize::MAX; steps.len()];
            for (at, i) in drawn.split([' ', ',']).filter(|i| !i.is_empty()).enumerate() {
                place[i.parse::<usize>().unwrap()] = at;
            }
            for (b, (_, over)) in steps.iter().enumerate() {
                assert_ne!(place[b], usize::MAX);
                assert!((0..b).all(|a| place[a] < place[b] || !meet(&steps[a].1, over)), "{size} {b}");
            }
        }
    }
}
