//! Grey glyphs by number, each with its masks at the steps that a baseline can be on within a pixel: a list that
//! scrolls by fractions of one takes the same letters from another step in every paint.

use std::rc::Rc;

use rune_text::ATLAS_SIZE;
use rune_text_raster::atlas::Atlas;
use rune_text_raster::atlas::place::{self, GLIDE_PHASES, Placed};

use super::again::{Repeated, letters};
use super::cache::FxMap;
use super::emit::{Look, Painter, Place, place_face, quarter, round};
use super::fonts::Face;
use super::fringe::Generation;
use super::layout::Layout;
use crate::render::{Glyph, ink, premultiply};
use dux_scene::Color;

const STEPS: usize = GLIDE_PHASES as usize;
/// More than a window shows at a time.
const MANY: usize = 4096;

#[derive(Clone, Copy, Default)]
struct Mask {
    /// Its corner from the pixel of its pen, and in the atlas.
    from: [i16; 2],
    at: [u16; 2],
    /// Nothing for a glyph without ink.
    size: [u16; 2],
    page: u8,
}

struct Known {
    face: u32,
    id: u32,
    /// Where in its pixel its pen is across, as the rasterizer takes it: by itself, and gliding.
    pen: [f32; 2],
    masks: [Option<Mask>; STEPS],
}

struct Of {
    face: Rc<Face>,
    place: place::Face,
    at: Place,
}

/// The glyphs drawn so far in this [`Generation`], which ends when a page of the atlas they are on does.
#[derive(Default)]
pub(crate) struct Greys {
    pub generation: Generation,
    faces: Vec<Of>,
    numbers: FxMap<(u32, u32, u8), u32>,
    glyphs: Vec<Known>,
    /// The pages masks are on, and what tells that they still are those.
    pages: Vec<(u16, u64)>,
}

impl Greys {
    /// Between paints: starts over once there are many.
    pub fn rest(&mut self) {
        if self.glyphs.len() > MANY {
            *self = Self::default();
        }
    }

    pub fn check(&mut self, atlas: &Atlas) {
        if self.pages.iter().any(|&(n, of)| of != atlas.page_gen(n)) {
            *self = Self::default();
        }
    }

    fn face(&mut self, face: &Rc<Face>, at: Place) -> u32 {
        let same = |of: &Of| {
            Rc::ptr_eq(&of.face, face)
                && of.at.k == at.k
                && (of.at.look.render, of.at.look.smoothing) == (at.look.render, at.look.smoothing)
        };
        let known = self.faces.iter().rposition(same).unwrap_or_else(|| {
            self.faces.push(Of { face: face.clone(), place: place_face(face, at.look.render), at });
            self.faces.len() - 1
        });
        known as u32
    }

    fn number(&mut self, face: u32, id: u32, step: u8, pen: [f32; 2]) -> u32 {
        let next = self.glyphs.len() as u32;
        let number = *self.numbers.entry((face, id, step)).or_insert(next);
        if number == next {
            self.glyphs.push(Known { face, id, pen, masks: [None; STEPS] });
        }
        number
    }
}

/// A text's glyphs, for wherever it moves but across by fractions of a pixel.
pub(super) struct Grey {
    look: Look,
    /// The text's place across, or that in its item for native text, which stands the same way in it.
    x: [f64; 2],
    generation: Generation,
    rows: Vec<Row>,
    glyphs: Vec<Letter>,
}

/// Glyphs on one baseline, in one colour.
struct Row {
    /// From the text's top, in device pixels.
    y: f64,
    color: Option<Color>,
    /// Where they end in the list.
    end: u32,
    texels: u32,
    /// The steps that all their masks are known at, a bit each.
    known: u8,
    /// Their masks' top and bottom, from the pixels of the baseline.
    reach: [i16; 2],
    /// And left and right, from where `x` counts.
    across: [i32; 2],
}

struct Letter {
    number: u32,
    /// Its pen's pixel, from the window's left or for native text from its item's.
    x: i32,
}

fn stands(at: Place) -> [f64; 2] {
    if at.look.is_native() { at.inner } else { [at.x, 0.0] }
}

/// The pixel a baseline is on, and how many steps below.
fn step(at: Place, y: f64) -> (f64, u8) {
    if at.look.is_native() {
        return (round(at.item[1]) + round(at.inner[1] + y), 0);
    }
    let y = at.y + y;
    let whole = (y + 1e-3).floor();
    match ((y - whole).max(0.0) as f32 * f32::from(GLIDE_PHASES)).round() as u8 {
        GLIDE_PHASES => (whole + 1.0, 0),
        step => (whole, step),
    }
}

impl Grey {
    pub fn holds(&self, at: Place, greys: &Greys) -> bool {
        self.x == stands(at)
            && (self.look.render, self.look.smoothing) == (at.look.render, at.look.smoothing)
            && self.generation == greys.generation
    }
}

impl Painter {
    /// `None` for a text that has more than grey glyphs.
    pub(super) fn grey_again(&mut self, l: &Layout, at: Place) -> Option<Grey> {
        let skia = self.raster.quarter_pens(at.look.smoothing);
        let (mut rows, mut glyphs) = (Vec::<Row>::new(), Vec::new());
        let mut last: Option<(*const Face, u32)> = None;
        letters(l, |face, g, [left, y], color| {
            if face.bitmap_offset().is_some() {
                return None;
            }
            let of = match last {
                Some((f, n)) if std::ptr::eq(f, &raw const **face) => n,
                _ => last.insert((&raw const **face, self.greys.face(face, at))).1,
            };
            let (x, phase, pen) = if at.look.is_native() {
                let pen = quarter(at.inner[0] + left * at.k);
                let glide = (pen - pen.floor()) as f32;
                (pen.floor() as f32, (glide * f32::from(GLIDE_PHASES)) as u8, [0.0, glide])
            } else {
                let x = (at.x + left * at.k) as f32;
                let ([whole, _], [phase, _]) =
                    place::place([x, 0.0], self.greys.faces[of as usize].place.size * at.k as f32, [0.0; 2], skia);
                (whole, phase, [x - whole, 0.0])
            };
            let y = y * at.k;
            if rows.last().is_none_or(|r| r.y != y || r.color != color) {
                let end = glyphs.len() as u32;
                let across = [i32::MAX, i32::MIN];
                rows.push(Row { y, color, end, texels: 0, known: 0, reach: [i16::MAX, i16::MIN], across });
            }
            glyphs.push(Letter { number: self.greys.number(of, g.id, phase, pen), x: x as i32 });
            rows.last_mut()?.end = glyphs.len() as u32;
            Some(())
        })?;
        rows.shrink_to_fit();
        glyphs.shrink_to_fit();
        Some(Grey { look: at.look, x: stands(at), generation: self.greys.generation, rows, glyphs })
    }

    /// Draws the masks of a row that it has yet to have at `step`. `None` if one of them is no grey mask, or has no
    /// room.
    fn know(&mut self, row: &mut Row, glyphs: &[Letter], step: u8) -> Option<()> {
        (row.texels, row.reach, row.across) = (0, [i16::MAX, i16::MIN], [i32::MAX, i32::MIN]);
        for g in glyphs {
            let m = self.known(g.number, step)?;
            if m.size[0] == 0 {
                continue;
            }
            row.texels += u32::from(m.size[0]) * u32::from(m.size[1]);
            row.reach = [row.reach[0].min(m.from[1]), row.reach[1].max(m.from[1] + m.size[1] as i16)];
            let left = g.x + i32::from(m.from[0]);
            row.across = [row.across[0].min(left), row.across[1].max(left + i32::from(m.size[0]))];
        }
        row.known |= 1 << step;
        Some(())
    }

    fn known(&mut self, number: u32, step: u8) -> Option<Mask> {
        let Known { face, id, pen: [pen, glide], masks } = &self.greys.glyphs[number as usize];
        if let Some(m) = masks[usize::from(step)] {
            return Some(m);
        }
        let (pen, glide, id) = (*pen, *glide, *id);
        let of = &self.greys.faces[*face as usize];
        self.quads.clear();
        self.raster.set_glide([glide, f32::from(step) / f32::from(GLIDE_PHASES)]);
        let placed = self.raster.push_glyph(
            &mut self.atlas,
            of.at.look.smoothing,
            &of.place,
            of.face.shapes(of.at.look.render).0,
            id,
            [pen, 0.0],
            of.at.k as f32,
            0,
            0,
            &mut self.quads,
        );
        let mask = match (placed, &self.quads[..]) {
            (Placed::Empty(_), []) => Mask::default(),
            (Placed::Atlas(..), [q]) if q.color == 0 && q.outline.is_none() && !q.lcd => {
                let page = q.uv[1] as u32 / ATLAS_SIZE;
                if self.greys.pages.iter().all(|p| u32::from(p.0) != page) {
                    self.greys.pages.push((page as u16, self.atlas.page_gen(page as u16)));
                }
                let [x, y, w, h] = q.rect;
                let at = [q.uv[0] as u16, (q.uv[1] as u32 % ATLAS_SIZE) as u16];
                Mask { from: [x as i16, y as i16], at, size: [w as u16, h as u16], page: page as u8 }
            }
            _ => return None,
        };
        self.greys.glyphs[number as usize].masks[usize::from(step)] = Some(mask);
        Some(mask)
    }

    /// `None`, and nothing in `out`, if its masks aren't all there on one page.
    pub(super) fn repeat_grey(
        &mut self,
        g: &mut Grey,
        at: Place,
        (color, opacity): (Color, f32),
        (clip, node): ([f32; 4], u32),
        out: &mut Vec<Glyph>,
    ) -> Option<Repeated> {
        let (left, start) = (if at.look.is_native() { round(at.item[0]) as i32 } else { 0 }, out.len());
        let (mut page, mut texels, mut from) = (None, 0, 0);
        let mut area = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut fine = Some(());
        for row in &mut g.rows {
            let glyphs = &g.glyphs[from as usize..row.end as usize];
            from = row.end;
            let (y, step) = step(at, row.y);
            if row.known & 1 << step == 0 {
                fine = self.know(row, glyphs, step);
                self.raster.set_glide([0.0; 2]);
                if fine.is_none() {
                    break;
                }
            }
            if row.reach[0] >= row.reach[1] {
                continue;
            }
            let y = y as f32;
            let [top, bottom] = row.reach.map(|r| y + f32::from(r));
            let [x0, x1] = row.across.map(|x| (left + x) as f32);
            area = [area[0].min(x0), area[1].min(top), area[2].max(x1), area[3].max(bottom)];
            if bottom <= clip[1] || top >= clip[3] {
                continue;
            }
            texels += row.texels;
            let fill = premultiply(row.color.unwrap_or(color), opacity);
            let node = node | Glyph::power(self.exponent(fill));
            let fill = ink(fill);
            for g in glyphs {
                let Some(m) = self.greys.glyphs[g.number as usize].masks[usize::from(step)] else { continue };
                if m.size[0] == 0 {
                    continue;
                }
                if *page.get_or_insert(m.page) != m.page {
                    fine = None;
                    break;
                }
                let corner = [(left + g.x + i32::from(m.from[0])) as f32, y + f32::from(m.from[1])];
                let rect = [corner[0], corner[1], m.size[0].into(), m.size[1].into()];
                out.extend(Glyph::cut(rect, m.at.map(f32::from), fill, clip, node));
            }
        }
        // A page may have made room for one of them.
        let generation = self.greys.generation;
        self.greys.check(&self.atlas);
        if fine.is_none() || self.greys.generation != generation {
            out.truncate(start);
            return None;
        }
        let page = page.unwrap_or(0);
        self.atlas.touch(page.into(), texels);
        Some(Repeated { page: Some(page), area: Some(if area[0] < area[2] { area } else { [0.0; 4] }) })
    }
}
