//! Glyphs with coverage for each colour channel, as Qt draws `Text.QtRendering` on macOS: the channels are a
//! third of a pixel beside each other.
//!
//! Qt draws these from distance fields, so coverage here follows from the distance to the outline too. How is measured
//! on Qt's own pictures of text from 8 to 52 pixels, black on white.
//!
//! Rune colours edges as well, but not on Metal, whose device it says can't blend by channel.

use std::sync::atomic::{AtomicU64, Ordering};

use dux_scene::{Path, PathEl, Point};

use super::cache::FxMap;
use crate::shelves::Shelves;

/// How far from the outline a pixel is still partly covered.
const REACH: f64 = 0.7;

/// By how much Qt thickens text of `size` device pixels, to each side.
fn bias(size: f32) -> f64 {
    ((16.0 - f64::from(size)) * 0.012).clamp(0.0, 0.055)
}

/// Steps per pixel that a glyph is placed in.
pub const STEPS: f64 = 8.0;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    /// The font's file, and the font in it.
    pub font: (u64, u32),
    pub coords: u64,
    pub glyph: u32,
    /// In device pixels, as bits.
    pub size: u32,
    pub oblique: bool,
    pub bold: bool,
}

/// A glyph by the number it got, and where the pen is in its pixel, in [`STEPS`].
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Phased(u32);

impl Phased {
    pub fn new(glyph: u32, [x, y]: [u8; 2]) -> Self {
        Self(glyph << 6 | u32::from(x) << 3 | u32::from(y))
    }

    pub fn down(self, y: u8) -> Self {
        Self(self.0 & !7 | u32::from(y))
    }
}

/// A glyph's place in the texture, and from the pen's pixel to its left top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub at: (u32, u32),
    pub size: (u32, u32),
    pub from: (i32, i32),
}

/// Texels the texture has yet to get.
pub(crate) struct Upload {
    pub at: (u32, u32),
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

/// A time in which glyphs keep their numbers and places. No two are the same, as a layout may be drawn by several
/// engines and remembers the numbers that one gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Generation(u64);

impl Generation {
    pub fn number(self) -> u64 {
        self.0
    }
}

impl Default for Generation {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Default)]
pub(crate) struct Fringes {
    glyphs: FxMap<Key, u32>,
    spots: FxMap<Phased, Option<Spot>>,
    shelves: Shelves,
    uploads: Vec<Upload>,
    /// Set when a glyph found no room, which spoils the frame being built.
    pub full: bool,
    /// Changes when glyphs lose their places.
    pub generation: Generation,
    edges: Vec<Edge>,
    crossings: Vec<(f64, i32)>,
    within: Vec<bool>,
    near: Vec<f32>,
}

impl Fringes {
    pub fn size(&self) -> (u32, u32) {
        self.shelves.size()
    }

    /// Those since they were last drained.
    pub fn uploads(&mut self) -> &mut Vec<Upload> {
        &mut self.uploads
    }

    pub fn masks(&self) -> usize {
        self.spots.len()
    }

    /// The coverage of green in the glyph at `at`, which must not have been taken yet.
    #[cfg(test)]
    pub fn green(&self, at: (u32, u32)) -> Vec<u8> {
        let u = self.uploads.iter().find(|u| u.at == at).expect("an upload");
        u.rgba.as_chunks::<4>().0.iter().map(|c| c[1]).collect()
    }

    /// As [`Shelves::make_room`].
    pub fn make_room(&mut self, max: u32, attempt: u32) -> bool {
        self.glyphs.clear();
        self.spots.clear();
        self.uploads.clear();
        self.full = false;
        self.generation = Generation::default();
        self.shelves.make_room(max, attempt)
    }

    /// Once a paint, ahead of its glyphs.
    pub fn tick(&mut self) {
        self.shelves.tick();
    }

    /// Starts over once the texture is large. Whether it did.
    pub fn rest(&mut self) -> bool {
        let over = self.shelves.rest();
        if over {
            self.glyphs.clear();
            self.spots.clear();
            self.generation = Generation::default();
        }
        over
    }

    /// The number of a glyph, for as long as [`Fringes::generation`] stays.
    pub fn number(&mut self, key: Key) -> u32 {
        let next = self.glyphs.len() as u32;
        *self.glyphs.entry(key).or_insert(next)
    }

    /// `None` where [`Fringes::get`] has yet to draw it, `Some(None)` for a glyph without ink.
    pub fn drawn(&self, key: Phased) -> Option<Option<Spot>> {
        self.spots.get(&key).copied()
    }

    /// `path` draws the glyph in `size` device pixels from its pen, y down. `None` for one without ink or room.
    pub fn get(&mut self, key: Phased, size: f32, path: impl FnOnce() -> Path) -> Option<Spot> {
        if let Some(spot) = self.spots.get(&key) {
            return *spot;
        }
        let path = path();
        let phase = [key.0 >> 3 & 7, key.0 & 7].map(|p| f64::from(p) / STEPS);
        let spot = if path.0.is_empty() { None } else { Some(self.draw(&path, size, phase)?) };
        self.spots.insert(key, spot);
        spot
    }

    fn draw(&mut self, path: &Path, size: f32, phase: [f64; 2]) -> Option<Spot> {
        let b = path.control_box().translate(phase[0], phase[1]);
        let (x0, x1) = ((b.x - REACH - 1.0 / 3.0).floor(), (b.right() + REACH + 1.0 / 3.0).ceil());
        let (y0, y1) = ((b.y - REACH).floor(), (b.bottom() + REACH).ceil());
        let bias = bias(size);
        let size = ((x1 - x0) as u32, (y1 - y0) as u32);
        let Some(at) = self.shelves.alloc(size) else {
            self.full = true;
            return None;
        };
        flatten(path, [phase[0] - x0, phase[1] - y0], &mut self.edges);
        let (w, h) = (size.0 as usize * 3, size.1 as usize);
        self.inside(w, h);
        self.distances(w, h);
        let mut rgba = Vec::with_capacity(size.0 as usize * h * 4);
        for (inside, near) in self.within.as_chunks::<3>().0.iter().zip(self.near.as_chunks::<3>().0) {
            let [r, g, b] = [0, 1, 2].map(|c| {
                let d = f64::from(near[c]).sqrt() * if inside[c] { 1.0 } else { -1.0 };
                let t = ((d + bias) / REACH / 2.0 + 0.5).clamp(0.0, 1.0);
                (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8
            });
            rgba.extend([r, g, b, r.max(g).max(b)]);
        }
        self.uploads.push(Upload { at, size, rgba });
        Some(Spot { at, size, from: (x0 as i32, y0 as i32) })
    }

    /// Whether the middle of each third of a pixel is in the shape.
    fn inside(&mut self, w: usize, h: usize) {
        self.within.clear();
        self.within.resize(w * h, false);
        for (row, y) in self.within.chunks_exact_mut(w).zip(0..) {
            let y = f64::from(y) + 0.5;
            self.crossings.clear();
            self.crossings.extend(self.edges.iter().filter_map(|e| e.crossing(y)));
            self.crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in self.crossings.windows(2) {
                winding += pair[0].1;
                if winding != 0 {
                    let third = |x: f64| ((x * 3.0 - 0.5).ceil().max(0.0) as usize).min(w);
                    row[third(pair[0].0)..third(pair[1].0)].fill(true);
                }
            }
        }
    }

    /// The square of how far the outline is from the middle of each third of a pixel, as far as [`REACH`].
    fn distances(&mut self, w: usize, h: usize) {
        self.near.clear();
        self.near.resize(w * h, f32::MAX);
        for e in &self.edges {
            // In pieces, as a contour can run into another one.
            let n = (e.length() / PIECE).ceil().max(1.0);
            for i in 0..n as u32 {
                let piece = Edge(e.at(f64::from(i) / n), e.at(f64::from(i + 1) / n));
                if self.buried(&piece) {
                    continue;
                }
                let Edge(a, b) = piece;
                let first = |v: f64, k: f64| ((v - REACH) * k - 0.5).ceil().max(0.0) as usize;
                let last =
                    |v: f64, k: f64, n: usize| (((v + REACH) * k - 0.5).floor() + 1.0).clamp(0.0, n as f64) as usize;
                for y in first(a[1].min(b[1]), 1.0)..last(a[1].max(b[1]), 1.0, h) {
                    for x in first(a[0].min(b[0]), 3.0)..last(a[0].max(b[0]), 3.0, w) {
                        let d = piece.distance([(x as f64 + 0.5) / 3.0, y as f64 + 0.5]) as f32;
                        let near = &mut self.near[y * w + x];
                        *near = near.min(d);
                    }
                }
            }
        }
    }

    /// The shape is on both sides of `e`, where contours overlap.
    fn buried(&self, e: &Edge) -> bool {
        let (m, len) = (e.at(0.5), e.length());
        if len == 0.0 {
            return true;
        }
        let off = [(e.1[1] - e.0[1]) / len * 0.01, (e.0[0] - e.1[0]) / len * 0.01];
        [1.0, -1.0].iter().all(|s| {
            let p = [m[0] + off[0] * s, m[1] + off[1] * s];
            let winding = |e: &Edge| e.crossing(p[1]).filter(|c| c.0 < p[0]).map_or(0, |c| c.1);
            self.edges.iter().map(winding).sum::<i32>() != 0
        })
    }
}

/// Pixels of an outline taken as on the edge of the shape, or not, as one.
const PIECE: f64 = 0.5;

/// A line in pixels.
pub(super) struct Edge(pub [f64; 2], pub [f64; 2]);

impl Edge {
    fn at(&self, t: f64) -> [f64; 2] {
        [0, 1].map(|i| self.0[i] + (self.1[i] - self.0[i]) * t)
    }

    fn length(&self) -> f64 {
        (self.1[0] - self.0[0]).hypot(self.1[1] - self.0[1])
    }

    /// Where it crosses the row at `y`, and which way.
    pub fn crossing(&self, y: f64) -> Option<(f64, i32)> {
        let Edge(a, b) = self;
        let down = a[1] <= y && b[1] > y;
        (down || (b[1] <= y && a[1] > y))
            .then(|| (a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]), if down { 1 } else { -1 }))
    }

    /// The square of the distance to `p`.
    fn distance(&self, p: [f64; 2]) -> f64 {
        let Edge(a, b) = self;
        let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
        let len = d[0] * d[0] + d[1] * d[1];
        let t = if len > 0.0 { ((q[0] * d[0] + q[1] * d[1]) / len).clamp(0.0, 1.0) } else { 0.0 };
        (q[0] - d[0] * t).powi(2) + (q[1] - d[1] * t).powi(2)
    }
}

/// The control points of a cubic curve that runs as the quadratic one around `a`.
pub(super) fn cubic_of(from: [f64; 2], a: [f64; 2], to: [f64; 2]) -> [[f64; 2]; 4] {
    let third = |end: [f64; 2]| [0, 1].map(|i| end[i] + (a[i] - end[i]) * 2.0 / 3.0);
    [from, third(from), third(to), to]
}

/// The lines of `path`, moved by `by`, with its contours closed.
pub(super) fn flatten(path: &Path, by: [f64; 2], out: &mut Vec<Edge>) {
    let p = |p: Point| [p.x + by[0], p.y + by[1]];
    let (mut at, mut start) = ([0.0; 2], [0.0; 2]);
    out.clear();
    for e in &path.0 {
        let control = match *e {
            PathEl::Move(a) => {
                out.push(Edge(at, start));
                (at, start) = (p(a), p(a));
                continue;
            }
            PathEl::Line(a) => [at, at, p(a), p(a)],
            PathEl::Quad(a, b) => cubic_of(at, p(a), p(b)),
            PathEl::Cubic(a, b, c) => [at, p(a), p(b), p(c)],
            PathEl::Close => [at, at, start, start],
        };
        let [a, b, c, d] = control;
        // Off by less than a hundredth of a pixel.
        let bend = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1]);
        let steps = (bend(a, b, c).max(bend(b, c, d)) * 75.0).sqrt().ceil().max(1.0);
        let steps = if matches!(e, PathEl::Line(_) | PathEl::Close) { 1.0 } else { steps };
        for i in 1..=steps as u32 {
            let t = f64::from(i) / steps;
            let s = 1.0 - t;
            let next = [0, 1].map(|i| s * s * s * a[i] + 3.0 * s * t * (s * b[i] + t * c[i]) + t * t * t * d[i]);
            out.push(Edge(at, next));
            at = next;
        }
    }
    out.push(Edge(at, start));
}
