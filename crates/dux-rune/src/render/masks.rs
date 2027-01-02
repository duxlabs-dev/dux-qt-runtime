//! Coverage masks of paths, rasterized with exact area coverage at the pixels they land on and kept in one texture.
//! Those a paint needs get their places while it is prepared, and are drawn together after.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use dux_scene::{Affine, Cap, FillRule, Join, Path, PathEl, Point, Stroke};
use rune_gpu as gpu;
use rune_svg as svg;

use super::sheet::Sheet;
use crate::gpu::Gpu;
use crate::share::share;
use crate::shelves::Shelves;
use crate::text::cache::{Fx, FxMap};

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    /// The one [`Shapes`] has for its shape.
    path: *const Path,
    /// Fill rule, or the stroke's numbers.
    style: Vec<u64>,
    matrix: [u64; 4],
    /// Where the path's origin and the window fall relative to whole pixels.
    origin: [u64; 2],
    window: [i32; 4],
    antialias: bool,
}

/// Tells paths of the same shape: a window that opens again makes all of its paths anew.
#[derive(Default)]
struct Shapes {
    /// The path seen first with the shape of the one at an address, and that one, so that the address isn't used again.
    seen: FxMap<*const Path, (Rc<Path>, Rc<Path>)>,
    /// Those seen first, by a hash of their elements.
    first: FxMap<u64, Vec<Rc<Path>>>,
    /// As many of `seen` as may come before the ones that are gone are looked for.
    enough: usize,
}

impl Shapes {
    fn first(&mut self, path: &Rc<Path>) -> Rc<Path> {
        if let Some((first, _)) = self.seen.get(&Rc::as_ptr(path)) {
            return first.clone();
        }
        if self.seen.len() >= self.enough {
            self.forget();
            self.enough = self.seen.len() * 2 + 64;
        }
        let same = self.first.entry(hash(path)).or_default();
        let first = same.iter().find(|p| *p == path).cloned().unwrap_or_else(|| {
            same.push(path.clone());
            path.clone()
        });
        self.seen.insert(Rc::as_ptr(path), (first.clone(), path.clone()));
        first
    }

    /// Drops the paths that nothing else has any more, except the first of each shape.
    fn forget(&mut self) {
        self.seen.retain(|_, (first, path)| Rc::ptr_eq(first, path) || Rc::strong_count(path) > 1);
    }

    fn clear(&mut self) {
        *self = Self::default();
    }
}

fn hash(path: &Path) -> u64 {
    let mut h = Fx::default();
    for el in &path.0 {
        let (kind, points): (u8, &[Point]) = match el {
            PathEl::Move(a) => (0, &[*a]),
            PathEl::Line(a) => (1, &[*a]),
            PathEl::Quad(a, b) => (2, &[*a, *b]),
            PathEl::Cubic(a, b, c) => (3, &[*a, *b, *c]),
            PathEl::Close => (4, &[]),
        };
        kind.hash(&mut h);
        for p in points {
            (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
        }
    }
    h.finish()
}

#[derive(Clone, Copy)]
pub(crate) enum Style<'a> {
    Fill(FillRule),
    Stroke(&'a Stroke),
}

/// A mask that has its place, but is yet to be drawn.
struct Job {
    commands: Vec<svg::Command>,
    line: Line,
    transform: svg::Transform,
    antialias: bool,
    at: (u32, u32),
    size: (u32, u32),
}

enum Line {
    Fill(svg::Fill),
    Stroke { stroke: svg::path_stroke::Stroke, dashes: Vec<f32>, offset: f32 },
}

/// Path elements worth a thread of their own.
const SHARE: usize = 100;

pub(crate) struct Masks {
    pub sheet: Sheet,
    shapes: Shapes,
    /// Where each is in the texture.
    entries: FxMap<Key, (u32, u32)>,
    pub(super) shelves: Shelves,
    /// Set when a mask found no room, which spoils the frame being built.
    pub full: bool,
    /// Changes when masks lose their places.
    pub generation: u64,
    jobs: Vec<Job>,
}

impl Masks {
    pub fn new(g: &Gpu) -> Self {
        Self {
            sheet: Sheet::new(g, gpu::TextureFormat::R8Unorm),
            shapes: Shapes::default(),
            entries: FxMap::default(),
            shelves: Shelves::default(),
            full: false,
            generation: 0,
            jobs: Vec::new(),
        }
    }

    /// Empties the texture and, on repeated trouble within one frame, makes it larger. False at the GPU's limit.
    pub fn make_room(&mut self, g: &Gpu, attempt: u32) -> bool {
        self.clear();
        self.full = false;
        self.generation += 1;
        self.shelves.make_room(g.max_texture(), attempt)
    }

    /// Once a paint, ahead of its masks.
    pub fn tick(&mut self) {
        self.shelves.tick();
    }

    /// Starts over in a small texture once the one it has is large. Whether it did.
    pub fn rest(&mut self, g: &Gpu) -> bool {
        let over = self.shelves.rest();
        if over {
            self.clear();
            self.generation += 1;
            self.sheet = Sheet::new(g, gpu::TextureFormat::R8Unorm);
        }
        self.shapes.forget();
        over
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.shapes.clear();
        self.jobs.clear();
    }

    /// Where the mask of `window`, in whole device pixels, sits in the texture.
    pub fn get(
        &mut self,
        path: &Rc<Path>,
        style: Style<'_>,
        m: Affine,
        window: [i32; 4],
        antialias: bool,
    ) -> Option<(u32, u32)> {
        let [a, b, c, d, e, f] = m.0;
        let (ox, oy) = (e.floor(), f.floor());
        let first = self.shapes.first(path);
        let key = Key {
            path: Rc::as_ptr(&first),
            style: style.key(),
            matrix: [a, b, c, d].map(f64::to_bits),
            origin: [(e - ox).to_bits(), (f - oy).to_bits()],
            window: [window[0] - ox as i32, window[1] - oy as i32, window[2] - ox as i32, window[3] - oy as i32],
            antialias,
        };
        if let Some(at) = self.entries.get(&key) {
            return Some(*at);
        }
        let size = ((window[2] - window[0]) as u32, (window[3] - window[1]) as u32);
        let Some(at) = self.shelves.alloc(size) else {
            self.full = true;
            return None;
        };
        let p = |p: Point| svg::Point::new(p.x as f32, p.y as f32);
        let command = |el: &PathEl| match *el {
            PathEl::Move(a) => svg::Command::MoveTo(p(a)),
            PathEl::Line(a) => svg::Command::LineTo(p(a)),
            PathEl::Quad(a, b) => svg::Command::QuadTo(p(a), p(b)),
            PathEl::Cubic(a, b, c) => svg::Command::CurveTo(p(a), p(b), p(c)),
            PathEl::Close => svg::Command::Close,
        };
        // Relative to the window, so that far from the origin the numbers stay exact.
        let (mut x, mut y) = (e - f64::from(window[0]), f - f64::from(window[1]));
        if !antialias {
            // An edge through the middle of a pixel, as a thin line's on whole coordinates: OpenGL gives Qt's line the
            // pixels to the left and below, Metal those to the left and above.
            x -= TIE;
            y += if cfg!(target_os = "macos") { -TIE } else { TIE };
        }
        self.jobs.push(Job {
            commands: path.0.iter().map(command).collect(),
            line: style.line(),
            transform: svg::Transform::new(a as f32, b as f32, c as f32, d as f32, x as f32, y as f32),
            antialias,
            at,
            size,
        });
        self.entries.insert(key, at);
        Some(at)
    }

    /// Draws those that only have their places, once the frame needs no more.
    pub fn draw(&mut self, g: &Gpu) {
        if self.jobs.is_empty() {
            return;
        }
        let jobs = std::mem::take(&mut self.jobs);
        let elements: usize = jobs.iter().map(|j| j.commands.len()).sum();
        let drawn = share(jobs.len(), elements / SHARE, |all| {
            let mut scratch = svg::Scratch::new();
            all.map(|n| (n, jobs[n].draw(&mut scratch))).collect::<Vec<_>>()
        });
        self.sheet.fit(g, self.shelves.size());
        let mut drawn: Vec<(&Job, Vec<u8>)> = drawn.into_iter().flatten().map(|(n, mask)| (&jobs[n], mask)).collect();
        drawn.sort_unstable_by_key(|(job, _)| (job.at.1, job.at.0));
        for side_by_side in drawn.chunk_by(|(a, _), (b, _)| a.is_small() && b.is_small() && b.follows(a)) {
            let ((first, mask), (last, _)) = (&side_by_side[0], &side_by_side[side_by_side.len() - 1]);
            if side_by_side.len() == 1 {
                self.sheet.write(g, first.at, first.size, mask);
                continue;
            }
            let width = last.at.0 + last.size.0 - first.at.0;
            let height = side_by_side.iter().map(|(job, _)| job.size.1).max().unwrap_or_default();
            // What is below a lower one belongs to none.
            let mut all = vec![0; width as usize * height as usize];
            for (job, mask) in side_by_side {
                let (x, w) = ((job.at.0 - first.at.0) as usize, job.size.0 as usize);
                for (to, from) in all.chunks_exact_mut(width as usize).zip(mask.chunks_exact(w)) {
                    to[x..x + w].copy_from_slice(from);
                }
            }
            self.sheet.write(g, first.at, (width, height), &all);
        }
    }
}

impl Job {
    /// Whether copying it costs less than a transfer of its own.
    fn is_small(&self) -> bool {
        self.size.0 * self.size.1 <= 1 << 14
    }

    fn follows(&self, other: &Job) -> bool {
        self.at == (other.at.0 + other.size.0, other.at.1)
    }

    fn draw(&self, scratch: &mut svg::Scratch) -> Vec<u8> {
        let mask = svg::Mask::with_scratch(&self.commands, scratch);
        let mask = match &self.line {
            Line::Fill(fill) => mask.style(*fill),
            Line::Stroke { stroke, dashes, offset } => mask.style(*stroke).dashes(dashes, *offset),
        };
        let mut buffer = Vec::new();
        mask.transform(Some(self.transform))
            .crisp_edges(!self.antialias)
            .size(self.size.0, self.size.1)
            .render_into_vec(&mut buffer);
        // Nothing drawn comes back as an empty buffer.
        buffer.resize(self.size.0 as usize * self.size.1 as usize, 0);
        buffer
    }
}

/// Less than what shows, and enough to tell the halves of a pixel apart.
const TIE: f64 = 1.0 / 64.0;

impl Style<'_> {
    fn line(&self) -> Line {
        let s = match self {
            Style::Fill(FillRule::OddEven) => return Line::Fill(svg::Fill::EvenOdd),
            Style::Fill(FillRule::NonZero) => return Line::Fill(svg::Fill::NonZero),
            Style::Stroke(s) => s,
        };
        let stroke = svg::path_stroke::Stroke {
            width: s.width as f32,
            miter_limit: s.miter_limit as f32,
            cap: match s.cap {
                Cap::Flat => svg::Cap::Butt,
                Cap::Square => svg::Cap::Square,
                Cap::Round => svg::Cap::Round,
            },
            join: match s.join {
                Join::Miter => svg::Join::Miter,
                Join::Bevel => svg::Join::Bevel,
                Join::Round => svg::Join::Round,
            },
        };
        let dashes = s.dash.iter().map(|v| (v * s.width) as f32).collect();
        Line::Stroke { stroke, dashes, offset: (s.dash_offset * s.width) as f32 }
    }

    fn key(&self) -> Vec<u64> {
        match self {
            Style::Fill(rule) => vec![*rule as u64],
            Style::Stroke(s) => {
                let mut k = vec![2, s.width.to_bits(), s.cap as u64, s.join as u64, s.miter_limit.to_bits()];
                k.push(s.dash_offset.to_bits());
                k.extend(s.dash.iter().map(|d| d.to_bits()));
                k
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(to: f64) -> Rc<Path> {
        Rc::new(Path(vec![PathEl::Move(Point::new(0.0, 0.0)), PathEl::Line(Point::new(to, 1.0)), PathEl::Close]))
    }

    #[test]
    fn paths_of_a_shape_are_the_same() {
        let mut s = Shapes::default();
        let (a, other) = (line(4.0), line(5.0));
        assert!(Rc::ptr_eq(&s.first(&a), &a) && Rc::ptr_eq(&s.first(&other), &other));
        // As an animation makes them, and never at the address of one that is still known.
        for _ in 0..1000 {
            let again = line(4.0);
            assert!(Rc::ptr_eq(&s.first(&again), &a));
        }
        assert!(s.seen.len() < 200 && s.first.len() == 2);
        let kept = line(4.0);
        s.first(&kept);
        s.forget();
        assert_eq!(s.seen.len(), 3);
        assert!(Rc::ptr_eq(&s.first(&kept), &a));
    }
}
