//! Boxes and glyphs that stay on the GPU for as long as the list they are of does. When that moves, only how far goes
//! there: a scrolled page costs the same however much is in view.

use std::ops::Range;
use std::rc::Rc;

use bytemuck::cast_slice;
use rune_gpu as gpu;
use rune_gpu::util::DeviceExt;

use super::batch::{Area, Drawn, Step, size, union};
use super::cover::{WORTH, meeting};
use super::damage::Region;
use super::flatten::Op;
use super::lists::moved_box;
use super::quad::{Fill, Glyph};
use crate::gpu::Gpu;

/// A list with fewer things is copied into each frame: a draw of its own costs more.
pub(super) const LEAST: usize = if cfg!(test) { 6 } else { 256 };
/// How many things at a time are left out where they are out of sight.
const RUN: usize = if cfg!(test) { 2 } else { 64 };

struct Buffer {
    all: gpu::Buffer,
    /// The boxes come first, the glyphs from this byte on.
    glyphs: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Fills { opaque: bool },
    Glyphs { page: Option<u8> },
}

/// The pixels some things may touch, and how many they do.
struct Run {
    area: Area,
    pixels: f32,
}

/// Things of one kind next to each other in a buffer.
#[derive(Clone)]
pub(crate) struct Parked {
    buffer: Rc<Buffer>,
    pub kind: Kind,
    /// Those that are drawn, and the first there is.
    pub range: Range<u32>,
    first: u32,
    runs: Rc<[Run]>,
    /// The large boxes that hide all below them.
    covers: Rc<[Area]>,
    /// How far they are from where they were.
    pub by: [f32; 2],
    /// Whole pixels, to cut them to.
    pub clip: Area,
    /// Where the shaders find `by`.
    pub slot: u32,
}

impl Parked {
    pub fn moved(&self, by: [f32; 2], clip: Area) -> Self {
        Self { by: [self.by[0] + by[0], self.by[1] + by[1]], clip, ..self.clone() }
    }

    pub fn covers(&self) -> impl Iterator<Item = Area> {
        self.covers.iter().map(|a| meeting(moved_box(*a, self.by), self.clip))
    }

    /// The same without what lies out of sight at either end. `None` where that is all.
    pub fn seen(mut self, part: Option<&Region>) -> Option<Self> {
        let is_seen = |r: &Run| {
            let a = meeting(moved_box(r.area, self.by), self.clip);
            size(a) > 0.0 && part.is_none_or(|p| p.meets(&a))
        };
        let from = self.runs.iter().position(is_seen)?;
        let to = self.runs.iter().rposition(is_seen)? + 1;
        let at = |run: usize| self.first + (run * RUN) as u32;
        self.range = at(from)..at(to).min(self.range.end);
        Some(self)
    }

    /// About how many pixels are drawn within the box.
    pub fn pixels(&self, within: Area) -> f32 {
        let runs =
            (self.range.start - self.first) as usize / RUN..(self.range.end - self.first).div_ceil(RUN as u32) as usize;
        let seen = |r: &Run| {
            let a = moved_box(r.area, self.by);
            r.pixels * size(meeting(meeting(a, self.clip), within)) / size(a).max(1.0)
        };
        self.runs[runs].iter().map(seen).sum()
    }

    pub fn slice(&self) -> gpu::BufferSlice<'_> {
        match self.kind {
            Kind::Fills { .. } => self.buffer.all.slice(..self.buffer.glyphs),
            Kind::Glyphs { .. } => self.buffer.all.slice(self.buffer.glyphs..),
        }
    }
}

fn runs<T>(all: &[T], area: impl Fn(&T) -> Area) -> Rc<[Run]> {
    let run = |some: &[T]| Run {
        area: some.iter().map(&area).reduce(union).unwrap_or_default(),
        pixels: some.iter().map(|t| size(area(t))).sum(),
    };
    all.chunks(RUN).map(run).collect()
}

/// Moves what it can of `drawn` to the GPU, and has `steps` draw it from there.
pub(super) fn park(g: &Gpu, drawn: &mut Drawn, steps: &mut [Step]) {
    let some = |r: &Range<u32>| r.start as usize..r.end as usize;
    let (mut letters, mut rest) = (Vec::new(), Vec::new());
    let (mut fills, mut found) = (Vec::<Fill>::new(), Vec::new());
    for (i, step) in steps.iter_mut().enumerate() {
        match &mut step.op {
            Op::Fills { range, opaque } => {
                let all = &drawn.fills[some(range)];
                let first = fills.len() as u32;
                fills.extend_from_slice(all);
                let large = |f: &&Fill| *opaque && size(f.area()) >= WORTH;
                let covers = all.iter().filter(large).map(Fill::area).collect();
                found.push((
                    i,
                    Kind::Fills { opaque: *opaque },
                    first..fills.len() as u32,
                    runs(all, Fill::area),
                    covers,
                ));
            }
            Op::Glyphs { range, page } => {
                let all = &drawn.glyphs[some(range)];
                // Those that aren't go by clips and paints, which are somewhere else in each frame.
                if all.iter().all(Glyph::is_plain) {
                    let first = letters.len() as u32;
                    letters.extend_from_slice(all);
                    let runs = runs(all, |g| g.rect.map(f32::from));
                    found.push((i, Kind::Glyphs { page: *page }, first..letters.len() as u32, runs, Rc::default()));
                } else {
                    let first = rest.len() as u32;
                    rest.extend_from_slice(all);
                    *range = first..rest.len() as u32;
                }
            }
            _ => {}
        }
    }
    (drawn.fills, drawn.glyphs) = (Vec::new(), rest);
    if found.is_empty() {
        return;
    }
    let contents = [cast_slice(&fills), cast_slice::<_, u8>(&letters)].concat();
    let all = g.device.create_buffer_init(&gpu::util::BufferInitDescriptor {
        label: Some("dux list"),
        contents: &contents,
        usage: gpu::BufferUsages::VERTEX,
    });
    let buffer = Rc::new(Buffer { all, glyphs: size_of_val(&fills[..]) as u64 });
    for (i, kind, range, runs, covers) in found {
        let (first, clip) = (range.start, steps[i].area);
        let buffer = buffer.clone();
        steps[i].op = Op::Parked(Parked { buffer, kind, range, first, runs, covers, by: [0.0; 2], clip, slot: 0 });
    }
}
