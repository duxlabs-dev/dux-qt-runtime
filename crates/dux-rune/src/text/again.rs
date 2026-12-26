//! Texts drawn before, somewhere else: nearly all there is to do in a list that scrolls. Their glyphs are known by then,
//! and only have to be placed.

use std::rc::Rc;

use dux_scene::{Color, TextCmd, TextRender, TextStyleEffect};
use rune_text::{ATLAS_SIZE, FontSmoothing};
use rune_text_raster::atlas::place;

use super::emit::{Painter, Place, decorations, fringe_key, phase, place_face, round};
use super::fonts::{Face, Rules, UNIT};
use super::fringe::{Generation, Phased};
use super::grey::Grey;
use super::layout::Layout;
use super::shape::Glyph as Letter;
use crate::render::{Glyph, ink, premultiply};

/// What is kept of a text to draw it with, and what that holds for.
pub(crate) struct Again {
    k: f64,
    render: TextRender,
    asked: u8,
    glyphs: Glyphs,
}

enum Glyphs {
    /// It wasn't asked for often enough.
    Not,
    Never,
    Fringed(Fringed),
    Native(Native),
    Grey(Grey),
    /// Their masks aren't on one page, for as long as those pages stay.
    Apart(Generation),
}

/// Glyphs with colour at their edges, of a text that starts as far into a pixel across.
struct Fringed {
    x: f64,
    generation: Generation,
    glyphs: Vec<FringedGlyph>,
}

struct FringedGlyph {
    key: Phased,
    /// Its pen's pixel from the one the text starts in, and its baseline in device pixels from the text's top.
    x: i32,
    y: f64,
    color: Option<Color>,
}

/// Glyphs that stand the same way in their item, which is on whole pixels, as Qt's native ones do.
struct Native {
    /// The text's place in the item, in device pixels.
    inner: [f64; 2],
    /// What the masks are for.
    color: Color,
    ink: Color,
    smoothing: FontSmoothing,
    /// The page of the atlas they are on, and what tells that it still is that page.
    page: (u8, u64),
    texels: u32,
    /// From where to where they reach, in device pixels from the item's.
    across: [f32; 2],
    rows: Vec<Row>,
    glyphs: Vec<NativeGlyph>,
}

/// Glyphs on one baseline, in one colour.
struct Row {
    /// In device pixels from the item's.
    y: f32,
    color: Option<Color>,
    /// Where they end in the list.
    end: u32,
    /// Its masks' top and bottom, from the pixels of the baseline.
    reach: [f32; 2],
}

struct NativeGlyph {
    /// Of the mask's corner, in device pixels across from the item's, and down from the baseline.
    from: [f32; 2],
    size: [u16; 2],
    at: [u16; 2],
}

/// What a text came to that was drawn again.
pub(crate) struct Repeated {
    /// The page its masks are on. `None` for glyphs with colour at their edges, which are on none.
    pub page: Option<u8>,
    /// What it covers, where that is known closely, in sight or not.
    pub area: Option<[f32; 4]>,
}

/// As often as a list that stands still asks: to draw it, and to keep what came out.
const ASKED: u8 = 2;
const LINES: usize = 200;
/// In bytes, of a text that is likely in sight as a whole.
const SHORT: usize = 400;

fn same(a: Color, b: Color) -> bool {
    [a.r, a.g, a.b] == [b.r, b.g, b.b]
}

impl Painter {
    /// As [`Painter::emit`], for a text of no more than glyphs that it has drawn before. `None` if it didn't.
    pub fn repeat(
        &mut self,
        l: &Layout,
        cmd: &TextCmd,
        place: (f64, f64, f64),
        clips: ([f32; 4], u32),
        opacity: f32,
        out: &mut Vec<Glyph>,
    ) -> Option<Repeated> {
        let look = self.look(cmd);
        let plain = cmd.style == TextStyleEffect::Normal && cmd.selection.is_none();
        let (grey, short) = (self.rules == Rules::FreeType, l.shaped.text.len() <= SHORT);
        let is_native = cmd.render == TextRender::Native;
        if !plain || !(look.fringed || is_native || grey && short) || l.lines.len() > LINES {
            return None;
        }
        self.greys.check(&self.atlas);
        let (k, at) = (place.0, Place::new(place, cmd, look));
        let mut again = l.again.borrow_mut();
        let known = match &mut *again {
            Some(a) if a.k == k && a.render == cmd.render => {
                let holds = match &a.glyphs {
                    Glyphs::Fringed(f) => {
                        (f.x - (at.x - at.x.floor())).abs() < 1e-6 && f.generation == self.fringes.generation
                    }
                    Glyphs::Native(n) => {
                        same(n.color, cmd.color)
                            && n.inner == at.inner
                            && n.ink == self.ink
                            && n.smoothing == look.smoothing
                            && n.page.1 == self.atlas.page_gen(n.page.0.into())
                    }
                    Glyphs::Grey(g) => g.holds(at, &self.greys),
                    Glyphs::Apart(g) => *g == self.greys.generation,
                    Glyphs::Not | Glyphs::Never => true,
                };
                if !holds {
                    (a.asked, a.glyphs) = (0, Glyphs::Not);
                }
                a
            }
            a => a.insert(Again { k, render: cmd.render, asked: 0, glyphs: Glyphs::Not }.into()),
        };
        known.asked = known.asked.saturating_add(1);
        if matches!(known.glyphs, Glyphs::Not) {
            // Grey glyphs take less than drawing them otherwise even once.
            if known.asked <= ASKED && !(grey && short) {
                return None;
            }
            let glyphs = if grey {
                self.grey_again(l, at).map(Glyphs::Grey)
            } else if look.fringed {
                self.fringed_again(l, at).map(Glyphs::Fringed)
            } else {
                self.native_again(l, at, cmd.color).map(Glyphs::Native)
            };
            known.glyphs = glyphs.unwrap_or(Glyphs::Never);
        }
        match &mut known.glyphs {
            Glyphs::Grey(g) => {
                let drawn = self.repeat_grey(g, at, (cmd.color, opacity), clips, out);
                if drawn.is_none() {
                    known.glyphs = Glyphs::Apart(self.greys.generation);
                }
                drawn
            }
            Glyphs::Fringed(f) => self
                .repeat_fringed(f, at, (cmd.color, opacity), clips, out)
                .then_some(Repeated { page: None, area: None }),
            Glyphs::Native(n) => {
                let area = self.repeat_native(n, at, (cmd.color, opacity), clips, out);
                Some(Repeated { page: Some(n.page.0), area: Some(area) })
            }
            Glyphs::Not | Glyphs::Never | Glyphs::Apart(_) => None,
        }
    }

    fn repeat_fringed(
        &mut self,
        f: &Fringed,
        at: Place,
        (color, opacity): (Color, f32),
        (clip, node): ([f32; 4], u32),
        out: &mut Vec<Glyph>,
    ) -> bool {
        let (from, whole) = (out.len(), at.x.floor());
        let mut line = (f64::NAN, 0.0, 0);
        let mut inked = (None, ink(premultiply(color, opacity)));
        for g in &f.glyphs {
            if line.0 != g.y {
                let (top, step) = phase(at.y + g.y);
                line = (g.y, top, step);
            }
            let Some(spot) = self.fringes.drawn(g.key.down(line.2)) else {
                out.truncate(from);
                return false;
            };
            let Some(s) = spot else { continue };
            if inked.0 != g.color {
                inked = (g.color, ink(premultiply(g.color.unwrap_or(color), opacity)));
            }
            let left = whole as f32 + (g.x + s.from.0) as f32;
            let rect = [left, line.1 as f32 + s.from.1 as f32, s.size.0 as f32, s.size.1 as f32];
            out.extend(Glyph::cut(rect, [s.at.0 as f32, s.at.1 as f32], inked.1, clip, node));
        }
        true
    }

    fn repeat_native(
        &mut self,
        n: &Native,
        at: Place,
        (color, opacity): (Color, f32),
        (clip, node): ([f32; 4], u32),
        out: &mut Vec<Glyph>,
    ) -> [f32; 4] {
        self.atlas.touch(n.page.0.into(), n.texels);
        let [left, down] = at.item.map(|v| round(v) as f32);
        let (mut from, mut top, mut bottom) = (0, f32::MAX, f32::MIN);
        for row in &n.rows {
            let glyphs = &n.glyphs[from as usize..row.end as usize];
            from = row.end;
            let y = down + row.y;
            let reach = row.reach.map(|r| y + r);
            (top, bottom) = (top.min(reach[0]), bottom.max(reach[1]));
            if reach[1] <= clip[1] || reach[0] >= clip[3] {
                continue;
            }
            let fill = premultiply(row.color.unwrap_or(color), opacity);
            let node = node | Glyph::power(self.exponent(fill));
            let fill = ink(fill);
            for g in glyphs {
                let rect = [left + g.from[0], y + g.from[1], g.size[0].into(), g.size[1].into()];
                out.extend(Glyph::cut(rect, g.at.map(f32::from), fill, clip, node));
            }
        }
        let [x0, x1] = n.across.map(|x| left + x);
        if top < bottom { [x0, top, x1, bottom] } else { [0.0; 4] }
    }

    fn fringed_again(&mut self, l: &Layout, at: Place) -> Option<Fringed> {
        let x = at.x - at.x.floor();
        let mut glyphs = Vec::new();
        letters(l, |face, g, [left, y], color| {
            if !face.has_outlines() {
                return None;
            }
            let (whole, step) = phase(x + left * at.k);
            let key = fringe_key(&place_face(face, at.look.render), face, g.id, face.size * at.k as f32);
            let key = Phased::new(self.fringes.number(key), [step, 0]);
            glyphs.push(FringedGlyph { key, x: whole as i32, y: y * at.k, color });
            Some(())
        })?;
        glyphs.shrink_to_fit();
        Some(Fringed { x, generation: self.fringes.generation, glyphs })
    }

    fn native_again(&mut self, l: &Layout, at: Place, color: Color) -> Option<Native> {
        self.set_pipeline(at.look);
        let (mut rows, mut glyphs) = (Vec::<Row>::new(), Vec::new());
        let (mut page, mut texels, mut across) = (None, 0, [f32::MAX, f32::MIN]);
        let mut last: Option<(*const Face, place::Face)> = None;
        let mut inked = None;
        let whole = letters(l, |face, g, [left, y], own| {
            if face.bitmap_offset().is_some() {
                return None;
            }
            if last.as_ref().is_none_or(|(f, _)| !std::ptr::eq(*f, &raw const **face)) {
                last = Some((&raw const **face, place_face(face, at.look.render)));
            }
            let (_, pf) = last.as_ref()?;
            if inked != Some(own) {
                inked = Some(own);
                self.set_ink(own.unwrap_or(color));
            }
            let (x, step) = self.step(face, at.inner[0] + left * at.k, at.k);
            let (x, y) = (x as f32, round(at.inner[1] + y * at.k) as f32);
            self.push(pf, face, g.id, [step, 0.0], at);
            for q in &self.quads {
                let on = (q.uv[1] as u32 / ATLAS_SIZE) as u8;
                if q.color != 0 || q.outline.is_some() || q.lcd || *page.get_or_insert(on) != on {
                    return None;
                }
                let [a, b, w, h] = q.rect;
                if rows.last().is_none_or(|r| r.y != y || r.color != own) {
                    rows.push(Row { y, color: own, end: 0, reach: [0.0; 2] });
                }
                let row = rows.last_mut()?;
                row.reach = [row.reach[0].min(b), row.reach[1].max(b + h)];
                across = [across[0].min(x + a), across[1].max(x + a + w)];
                texels += (w * h) as u32;
                let (from, size) = ([x + a, b], [w as u16, h as u16]);
                glyphs.push(NativeGlyph { from, size, at: [q.uv[0] as u16, (q.uv[1] as u32 % ATLAS_SIZE) as u16] });
                row.end = glyphs.len() as u32;
            }
            Some(())
        });
        self.raster.set_glide([0.0; 2]);
        whole?;
        let page = page.unwrap_or(0);
        rows.shrink_to_fit();
        glyphs.shrink_to_fit();
        let page = (page, self.atlas.page_gen(page.into()));
        Some(Native {
            inner: at.inner,
            color,
            ink: self.ink,
            smoothing: at.look.smoothing,
            page,
            texels,
            across,
            rows,
            glyphs,
        })
    }
}

/// Tells `f` the glyphs of a text in the order they are drawn, with their pens in the text's own space and the colours
/// of their spans. `None` once `f` gives that, and for a text that has more to it than glyphs.
pub(super) fn letters(
    l: &Layout,
    mut f: impl FnMut(&Rc<Face>, Letter, [f64; 2], Option<Color>) -> Option<()>,
) -> Option<()> {
    let mut plain = l.backgrounds(0..l.lines.len()).is_empty();
    decorations(l, 0..l.lines.len(), |_, _| plain = false);
    if !plain {
        return None;
    }
    for (i, line) in l.lines.iter().enumerate() {
        let s = l.text_of(i);
        for p in l.pieces_of(i) {
            let run = &s.runs[p.run as usize];
            let (color, rise) = s.span(run).map_or((None, 0.0), |s| (s.color, f64::from(s.rise)));
            l.clusters(i, p, |c, left, _| {
                for g in l.glyphs(i, c) {
                    if plain {
                        let x = line.rect.x + f64::from(left) / UNIT + f64::from(g.x);
                        plain = f(&run.face, g, [x, line.baseline - rise + f64::from(g.y)], color).is_some();
                    }
                }
            });
        }
    }
    plain.then_some(())
}
