//! Glyphs and lines as Rune's paint instances.

use std::ops::Range;

use bytemuck::Zeroable;
use dux_scene::{Affine, Color, Path, PathEl, Point, Rect, TextCmd, TextRender, TextStyleEffect};
use rune_font::OutlineSink;
use rune_image::pixels::{Pixels, Placed};
use rune_paint::shader_consts::{
    IMAGE_FLAG_DISPLAY_P3, IMAGE_FLAG_LINEAR, IMAGE_FLAG_OPAQUE, IMAGE_FLAG_PREMULTIPLIED,
};
use rune_paint::{Instance, KIND_GLYPH, KIND_IMAGE, KIND_RECT};
use rune_text::{ATLAS_SIZE, Atlas, FontSmoothing, GlyphQuad};
use rune_text_raster::atlas::{COLOR_GLYPH_BUDGET, place};
use rune_text_raster::raster::macos::smoothing::{ApplePipeline, Cmd, Dilator};
use rune_text_raster::raster::{RasterState, synthetic_bold};

use super::fonts::{Face, Rules, UNIT};
use super::fringe::{Fringes, Key, Phased, STEPS, cubic_of};
use super::grey::Greys;
use super::layout::Layout;
use super::room::Room;
use crate::render::premultiply;

/// The kind of an instance that Rune can't draw: a glyph with coverage by colour channel, `uv` in the texture of
/// [`Fringes`].
pub const KIND_FRINGED: f32 = -1.0;

/// Places a colour glyph's image in the renderer's image atlas, as `rune_image`'s `ImageAtlas::place`.
pub type PlaceImage = Box<dyn FnMut(&Pixels, [f32; 2]) -> Option<Placed>>;

pub struct Painter {
    pub(super) rules: Rules,
    pub atlas: Atlas,
    pub(super) raster: RasterState,
    pub(super) smoothing: FontSmoothing,
    /// What native text is drawn as for its weight by CoreText's rules, whatever colour it is for. Qt takes white where
    /// its theme for macOS says that the look is dark, and black for the rest.
    pub(super) ink: Color,
    themed: bool,
    pub images: Option<PlaceImage>,
    pub fringes: Fringes,
    pub(super) greys: Greys,
    pub(super) quads: Vec<GlyphQuad>,
    /// The number of the paint at hand, and whether it stretches a text: see `stretch`.
    pub(super) paint: u32,
    pub restless: bool,
    pub(super) room: Room,
    pub(super) fringe_room: Room,
}

/// From layout to device pixels, for text that is only moved and scaled.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub k: f64,
    pub x: f64,
    pub y: f64,
    /// The same for the item, and from there to the text.
    pub item: [f64; 2],
    pub inner: [f64; 2],
    pub look: Look,
}

impl Place {
    /// `x` and `y` are the item's.
    pub fn new((k, x, y): (f64, f64, f64), cmd: &TextCmd, look: Look) -> Self {
        let inner = [cmd.origin.x * k, cmd.origin.y * k];
        Self { k, x: x + inner[0], y: y + inner[1], item: [x, y], inner, look }
    }
}

/// How glyphs are placed and their edges drawn.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub render: TextRender,
    pub smoothing: FontSmoothing,
    pub snap: Snap,
    /// By colour channel.
    pub fringed: bool,
}

impl Look {
    pub fn is_native(&self) -> bool {
        self.snap == Snap::Item
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Snap {
    /// To quarters of a pixel, as the rasterizer does.
    No,
    /// The item to whole pixels, whatever its text does in it: baselines to whole pixels there, and pens as
    /// [`Painter::step`] says.
    Item,
}

/// Where Qt has FreeType draw a glyph of native text whose pen is `x` pixels into the item. The nudge is for a sum that
/// falls just short of a quarter.
pub(super) fn quarter(x: f64) -> f64 {
    ((x + 1e-3) * 4.0).floor() / 4.0
}

/// Where in its pixel Qt draws a glyph of native text whose pen is `x` pixels into the line, on macOS.
///
/// Measured: CoreGraphics draws a glyph of `ppem` pixels at a few places in a pixel, fewer the larger it is. Qt cuts
/// the pen to one of them a 64th early and passes that on in 64ths, which CoreGraphics cuts again: a third, as 21/64,
/// becomes nothing.
pub(super) fn qt_phase(x: f64, ppem: f64) -> f64 {
    let steps = (1.0 + (100.0 / 3.0 / ppem).floor()).min(5.0);
    let step = ((x + 1.0 / 64.0) * steps + 1e-3).floor() / steps;
    ((step * 64.0).round() / 64.0 * steps + 1e-3).floor() / steps
}

struct Out<'a> {
    clip: [f32; 4],
    opacity: f32,
    out: &'a mut Vec<Instance>,
}

impl Out<'_> {
    fn rect(&mut self, at: Place, r: Rect, color: Color) {
        // Qt draws these without smoothing: a pixel is in if its middle is.
        let (x0, y0) = (round(at.x + r.x * at.k), round(at.y + r.y * at.k));
        let (x1, y1) = (round(at.x + r.right() * at.k), round(at.y + r.bottom() * at.k).max(y0 + 1.0));
        let rect = [x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32];
        self.push(rect, [0.0, KIND_RECT, 0.0, 1.0], premultiply(color, self.opacity), [0.0; 4]);
    }

    fn push(&mut self, rect: [f32; 4], params: [f32; 4], fill: [f32; 4], uv: [f32; 4]) {
        self.out.push(Instance { rect, fill, params, uv, clip: self.clip, ..Instance::zeroed() });
    }
}

/// The rasterizer picks a glyph's weight by the colour it is drawn in.
pub(super) fn ink(c: Color) -> rune_core::color::Color {
    let f = rune_core::color::srgb_decode;
    rune_core::color::Color { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
}

/// The scale and shift of `t`, when it does nothing else.
pub fn uniform(t: Affine) -> Option<(f64, f64, f64)> {
    let [a, b, c, d, e, f] = t.0;
    let close = |v: f64| v.abs() < 1e-6 * a.abs();
    (a > 0.0 && close(b) && close(c) && close(a - d)).then_some((a, e, f))
}

fn shifts(style: TextStyleEffect) -> (&'static [(f64, f64)], Color) {
    match style {
        TextStyleEffect::Normal => (&[], Color::TRANSPARENT),
        TextStyleEffect::Outline(c) => (&[(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)], c),
        TextStyleEffect::Raised(c) => (&[(0.0, 1.0)], c),
        TextStyleEffect::Sunken(c) => (&[(0.0, -1.0)], c),
    }
}

/// A line under, over or through text.
struct Stroke {
    left: f64,
    right: f64,
    /// The top, from the layout's.
    top: f64,
    thickness: f64,
    color: Option<Color>,
}

/// Underlines, overlines and strikeouts, as boxes in the layout with the span's colour. Like Qt's, they start on whole
/// pixels of it, a style doesn't copy them, and text of mixed sizes has one underline, that of the largest.
pub fn decorations(l: &Layout, lines: Range<usize>, mut f: impl FnMut(Rect, Option<Color>)) {
    let mut strokes: Vec<Stroke> = Vec::new();
    let mut add = |mut next: Vec<Stroke>| {
        strokes.append(&mut next);
    };
    for (i, line) in l.lines.iter().enumerate().take(lines.end).skip(lines.start) {
        let s = l.text_of(i);
        // The underline so far, and the size of the font it is of.
        let mut under: (Vec<Stroke>, f32) = (Vec::new(), 0.0);
        for p in l.pieces_of(i) {
            let run = &s.runs[p.run as usize];
            let (font, span) = (s.font_of(run), s.span(run));
            let (spec, m) = (&font.spec, &font.metrics);
            if !(spec.underline || spec.overline || spec.strikeout) || span.is_some_and(|s| s.object.is_some()) {
                add(std::mem::take(&mut under).0);
                continue;
            }
            let Some((x0, x1)) = l.shown(i, p) else { continue };
            let (left, right) = (line.rect.x + f64::from(x0) / UNIT, line.rect.x + f64::from(x1) / UNIT);
            let color = span.and_then(|s| s.color);
            let stroke =
                |at: f64| Stroke { left, right, top: (line.baseline + at).round(), thickness: m.line_width, color };
            if spec.underline {
                let own = stroke(m.underline_position);
                if spec.pixel_size > under.1 {
                    for s in &mut under.0 {
                        (s.top, s.thickness) = (own.top, own.thickness);
                    }
                    under.1 = spec.pixel_size;
                    under.0.push(own);
                } else {
                    let (top, thickness) = under.0.last().map_or((own.top, own.thickness), |s| (s.top, s.thickness));
                    under.0.push(Stroke { top, thickness, ..own });
                }
            } else {
                add(std::mem::take(&mut under).0);
            }
            let rise = span.map_or(0.0, |s| f64::from(s.rise));
            for (_, at) in [(spec.overline, m.ascent), (spec.strikeout, m.strikeout_position)].iter().filter(|o| o.0) {
                add(vec![stroke(-at - rise)]);
            }
        }
        add(under.0);
    }
    strokes.sort_by(|a, b| a.top.total_cmp(&b.top).then(a.left.total_cmp(&b.left)));
    let mut strokes = strokes.into_iter().peekable();
    while let Some(mut s) = strokes.next() {
        while let Some(n) = strokes.next_if(|n| {
            n.top == s.top && n.thickness == s.thickness && n.color == s.color && (n.left - s.right).abs() < 1e-6
        }) {
            s.right = n.right;
        }
        f(Rect::new(s.left, s.top, s.right - s.left, s.thickness), s.color);
    }
}

/// Whether Qt would have its theme for macOS, which it asks for the look.
pub(super) fn themed(asked: Option<&str>) -> bool {
    asked.and_then(|t| t.split(':').next()).is_none_or(|t| t.is_empty() || t == "cocoa")
}

pub(crate) fn qt_themed() -> bool {
    themed(std::env::var("QT_QPA_PLATFORMTHEME").ok().as_deref())
}

/// What colours glyphs: one colour for all of them, or the command's, its selection's and the spans'.
#[derive(Clone, Copy)]
enum Inks<'a> {
    One(Color),
    Of(&'a TextCmd),
}

impl Inks<'_> {
    /// The colour of the text at `byte`, of a span with `own`.
    fn at(&self, byte: usize, own: Option<Color>) -> Color {
        match self {
            Inks::One(color) => *color,
            Inks::Of(cmd) => match &cmd.selection {
                Some((range, chosen, _)) if range.contains(&byte) => *chosen,
                _ => own.unwrap_or(cmd.color),
            },
        }
    }
}

impl Painter {
    pub fn new(rules: Rules) -> Self {
        let mut p = Self {
            rules,
            atlas: Atlas::new(),
            raster: RasterState::empty(),
            smoothing: FontSmoothing::default(),
            ink: Color::BLACK,
            themed: qt_themed(),
            images: None,
            fringes: Fringes::default(),
            greys: Greys::default(),
            quads: Vec::new(),
            paint: 1,
            restless: false,
            room: Room::default(),
            fringe_room: Room::default(),
        };
        let mode = FontSmoothing::default();
        // Nothing here draws masks with a texel for each third of a pixel.
        p.set_smoothing(if mode.lcd() { FontSmoothing::WindfoilChromium } else { mode });
        p
    }

    /// Whether that changes how text comes out.
    pub fn set_dark(&mut self, dark: bool) -> bool {
        let ink = if dark && self.themed { Color::WHITE } else { Color::BLACK };
        std::mem::replace(&mut self.ink, ink) != ink && self.rules == Rules::CoreText
    }

    pub fn set_smoothing(&mut self, mode: FontSmoothing) {
        self.raster.set_font_smoothing(&mut self.atlas, &mut self.smoothing, mode);
    }

    /// Frees what the last frame didn't draw. Pages in `pinned`, a bit each, stay for instances kept from before.
    pub fn begin_frame(&mut self, pinned: u32) {
        // A scale from `u32::MAX` paints ago would only be taken for a new one.
        (self.paint, self.restless) = (self.paint.wrapping_add(1).max(1), false);
        self.atlas.begin_frame_with_pins(pinned, pinned != 0);
        // CoreText's masks may be replaced as soon as they are drawn.
        if self.rules == Rules::FreeType {
            super::fills::put_off(&mut self.atlas);
        }
        if self.raster.color_bytes > COLOR_GLYPH_BUDGET {
            self.raster.evict_unused_color_glyphs(false);
        }
        #[expect(clippy::iter_over_hash_type, reason = "all of them change the same way")]
        for c in self.raster.color_glyphs.values_mut() {
            c.used = false;
        }
        self.raster.color_used.fill(false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit(
        &mut self,
        l: &Layout,
        lines: Range<usize>,
        cmd: &TextCmd,
        at: (f64, f64, f64),
        clip: [f32; 4],
        opacity: f32,
        out: &mut Vec<Instance>,
    ) {
        let k = at.0;
        let at = Place::new(at, cmd, self.look(cmd));
        let mut out = Out { clip, opacity, out };
        for (r, color) in l.backgrounds(lines.clone()) {
            out.rect(at, r, color);
        }
        if let Some((range, _, back)) = &cmd.selection {
            for r in dux_scene::TextLayout::range_rects(l, range.clone()) {
                out.rect(at, r, *back);
            }
        }
        self.set_pipeline(at.look);
        let (copies, color) = shifts(cmd.style);
        for (dx, dy) in copies {
            let (dx, dy) = (dx * k, dy * k);
            let at = Place { x: at.x + dx, y: at.y + dy, item: [at.item[0] + dx, at.item[1] + dy], ..at };
            self.glyphs(l, lines.clone(), at, Inks::One(color), &mut out);
        }
        decorations(l, lines.clone(), |r, own| out.rect(at, r, own.unwrap_or(cmd.color)));
        self.glyphs(l, lines, at, Inks::Of(cmd), &mut out);
    }

    pub(super) fn look(&self, cmd: &TextCmd) -> Look {
        let render = cmd.render;
        let (smoothing, snap) = match (self.rules, render) {
            (Rules::FreeType, TextRender::Native) => (self.smoothing, Snap::Item),
            (Rules::FreeType, _) => (self.smoothing, Snap::No),
            (Rules::CoreText, TextRender::Native) => (FontSmoothing::On, Snap::Item),
            (Rules::CoreText, _) => (FontSmoothing::WindfoilChromium, Snap::No),
        };
        let plain = matches!(cmd.style, TextStyleEffect::Normal);
        let fringed = plain && self.rules == Rules::CoreText && render != TextRender::Native;
        Look { render, smoothing, snap, fringed }
    }

    pub(super) fn set_pipeline(&mut self, look: Look) {
        if self.rules == Rules::CoreText {
            // Its smoothing thickens glyphs, but only what Qt has it draw.
            let thick = look.smoothing == FontSmoothing::On;
            self.raster.set_apple_pipeline(if thick { ApplePipeline::SMOOTHED } else { ApplePipeline::UNSMOOTHED });
        }
    }

    /// Of the coverage in masks for text of this colour.
    pub(super) fn exponent(&self, fill: [f32; 4]) -> f32 {
        match self.rules {
            Rules::FreeType => self.raster.coverage_exponent(self.smoothing, fill),
            // Qt draws coverage as it is on macOS.
            Rules::CoreText => 1.0,
        }
    }

    pub(super) fn set_ink(&mut self, color: Color) {
        let ink = if self.rules == Rules::CoreText { ink(self.ink) } else { ink(color) };
        self.raster.set_glyph_color_inks(ink, &[]);
    }

    fn glyphs(&mut self, l: &Layout, lines: Range<usize>, at: Place, inks: Inks<'_>, out: &mut Out<'_>) {
        let mut current: Option<Color> = None;
        let mut fill = [0.0; 4];
        let mut exponent = 1.0;
        for (i, line) in l.lines.iter().enumerate().take(lines.end).skip(lines.start) {
            // Glyphs can pass their line's box, by less than its height.
            let (top, height) = (at.y + line.rect.y * at.k, (line.rect.h + l.rows[i].height) * at.k);
            if top + 2.0 * height < f64::from(out.clip[1]) || top - height > f64::from(out.clip[3]) {
                continue;
            }
            let s = l.text_of(i);
            for p in l.pieces_of(i) {
                let run = &s.runs[p.run as usize];
                let (face, span) = (&*run.face, s.span(run));
                let (own, rise) = span.map_or((None, 0.0), |s| (s.color, f64::from(s.rise)));
                let pf = place_face(face, at.look.render);
                l.clusters(i, p, |c, left, _| {
                    let glyphs = l.glyphs(i, c);
                    if glyphs.len() == 0 {
                        return;
                    }
                    let want = inks.at(l.byte(i, c), own);
                    if current != Some(want) {
                        current = Some(want);
                        fill = premultiply(want, out.opacity);
                        exponent = self.exponent(fill);
                        self.set_ink(want);
                    }
                    for g in glyphs {
                        let x = (line.rect.x + f64::from(left) / UNIT + f64::from(g.x)) * at.k;
                        let y = (line.baseline - rise + f64::from(g.y)) * at.k;
                        self.glyph(&pf, face, g.id, [x, y], at, fill, exponent, out);
                    }
                });
            }
        }
        self.raster.set_glide([0.0; 2]);
    }

    #[allow(clippy::too_many_arguments)]
    fn glyph(
        &mut self,
        pf: &place::Face,
        face: &Face,
        id: u32,
        [dx, dy]: [f64; 2],
        at: Place,
        fill: [f32; 4],
        exponent: f32,
        out: &mut Out<'_>,
    ) {
        let (x, y) = (at.x + dx, at.y + dy);
        if at.look.fringed && face.has_outlines() {
            return self.fringed(pf, face, id, [x, y], at, fill, out);
        }
        let snap = if face.bitmap_offset().is_some() { Snap::Item } else { at.look.snap };
        // What doesn't depend on where the text is stays out of what does, or it would come out another way there.
        let mut whole = [0.0; 2];
        let pen = match snap {
            Snap::Item => {
                let ([left, top], [x, y]) = (at.item.map(round), at.inner);
                let (pixel, step) = self.step(face, x + dx, at.k);
                whole = [left + pixel, top + round(y + dy)].map(|v| v as f32);
                [step, 0.0]
            }
            Snap::No => {
                // The rasterizer puts baselines on whole pixels, but a glide moves them by quarters.
                // The nudge is for a sum that falls just short of one.
                let whole = (y + 1e-3).floor();
                self.raster.set_glide([0.0, (y - whole).max(0.0) as f32]);
                [x as f32, whole as f32]
            }
        };
        self.push(pf, face, id, pen, at);
        for q in &mut self.quads {
            if q.color != 0 {
                if let Some(offset) = face.bitmap_offset() {
                    let [dx, dy] = offset.map(|v| v * at.k as f32);
                    let drawn = face.drawn_size() * at.k as f32;
                    q.rect[0] = (pen[0] + dx + 0.35).floor();
                    q.rect[1] = (pen[1] + dy - drawn).floor();
                    (q.rect[2], q.rect[3]) = (drawn.round(), drawn.round());
                }
                (q.rect[0], q.rect[1]) = (q.rect[0] + whole[0], q.rect[1] + whole[1]);
                let Some(place) = &mut self.images else {
                    super::shape::say_once("colour glyphs need RuneText::set_image_placer to draw");
                    continue;
                };
                self.raster.touch_color_glyph(q.color);
                let Some(image) = self.raster.color_glyph_opt(q.color).and_then(|p| place(p, [q.rect[2], q.rect[3]]))
                else {
                    continue;
                };
                let params = [image.page as f32, KIND_IMAGE, image_flags(&image) as f32, 1.0];
                out.push(q.rect, params, [0.0, 0.0, 0.0, fill[3]], image.rect.map(|v| v as f32));
            } else {
                let page = q.uv[1] as u32 / ATLAS_SIZE;
                let uv = [q.uv[0], q.uv[1] - (page * ATLAS_SIZE) as f32, 0.0, 0.0];
                let rect = [q.rect[0] + whole[0], q.rect[1] + whole[1], q.rect[2], q.rect[3]];
                out.push(rect, [0.0, KIND_GLYPH, page as f32, exponent], fill, uv);
            }
        }
    }

    /// The pixel a pen of native text is drawn from, `x` pixels into its item, and what to give the rasterizer for the
    /// rest: it has steps of its own, but glides by any quarter.
    pub(super) fn step(&mut self, face: &Face, x: f64, k: f64) -> (f64, f32) {
        let quarters = self.rules == Rules::FreeType && face.bitmap_offset().is_none();
        let pen = if quarters { quarter(x) } else { qt_phase(x, f64::from(face.drawn_size()) * k) };
        let rest = (pen - pen.floor()) as f32;
        self.raster.set_glide(if quarters { [rest, 0.0] } else { [0.0; 2] });
        (pen.floor(), if quarters { 0.0 } else { rest })
    }

    /// Leaves what draws a glyph in `quads`.
    pub(super) fn push(&mut self, pf: &place::Face, face: &Face, id: u32, pen: [f32; 2], at: Place) {
        self.quads.clear();
        let coords = face.shapes(at.look.render).0;
        let Self { raster, atlas, quads, .. } = self;
        raster.push_glyph(atlas, at.look.smoothing, pf, coords, id, pen, at.k as f32, 0, 0, quads);
    }

    /// A glyph with its pen at `x`, `y`, coloured at its edges.
    #[allow(clippy::too_many_arguments)]
    fn fringed(
        &mut self,
        pf: &place::Face,
        face: &Face,
        glyph: u32,
        pen: [f64; 2],
        at: Place,
        fill: [f32; 4],
        out: &mut Out<'_>,
    ) {
        let [(x, px), (y, py)] = pen.map(phase);
        let render = at.look.render;
        let size = face.size * at.k as f32;
        let number = self.fringes.number(fringe_key(pf, face, glyph, size));
        let spot = self.fringes.get(Phased::new(number, [px, py]), size, || {
            let mut path = Path::default();
            let k = f64::from(face.size / face.units_per_em) * at.k;
            let sink = PathSink { path: &mut path, k, slant: face.slant().into(), x: 0.0, y: 0.0 };
            draw_glyph(face, glyph, render, sink);
            path
        });
        let Some(s) = spot else { return };
        let left = x as f32 + s.from.0 as f32;
        let top = y as f32 + s.from.1 as f32;
        let uv = [s.at.0 as f32, s.at.1 as f32, 0.0, 0.0];
        out.push([left, top, s.size.0 as f32, s.size.1 as f32], [0.0, KIND_FRINGED, 0.0, 1.0], fill, uv);
    }
}

pub(super) fn place_face(face: &Face, render: TextRender) -> place::Face {
    place::Face {
        font: face.data.clone(),
        size: face.drawn_size(),
        coords_key: face.shapes(render).1,
        skew: face.lean(),
        bold: face.thickened(render),
        baseline: 0.0,
    }
}

pub(super) fn fringe_key(pf: &place::Face, face: &Face, glyph: u32, size: f32) -> Key {
    Key {
        font: (pf.font.data.id(), pf.font.index),
        coords: pf.coords_key,
        glyph,
        size: size.to_bits(),
        oblique: face.oblique,
        bold: pf.bold,
    }
}

/// Halves go up on both sides of 0: a text is the same wherever it is.
pub(super) fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// The pixel a pen is in, and the step in it.
pub(super) fn phase(v: f64) -> (f64, u8) {
    let steps = round(v * STEPS);
    let whole = (steps / STEPS).floor();
    (whole, (steps - whole * STEPS) as u8)
}

/// The outline of `glyph` in `sink`'s path, as `render` draws it.
fn draw_glyph(face: &Face, glyph: u32, render: TextRender, mut sink: PathSink<'_>) {
    let from = sink.path.0.len();
    let k = sink.k * f64::from(face.units_per_em / face.size);
    face.outline(glyph, face.shapes(render).0, &mut sink);
    if face.thickened(render) {
        embolden(sink.path, from, (f64::from(synthetic_bold::stroke(face.size)) / 2.0 * k) as f32);
    }
}

fn image_flags(p: &Placed) -> u32 {
    let on = |yes: bool, flag: u32| if yes { flag } else { 0 };
    on(p.premultiplied, IMAGE_FLAG_PREMULTIPLIED)
        | on(p.gamut == rune_image::ColorGamut::DisplayP3, IMAGE_FLAG_DISPLAY_P3)
        | on(p.linear, IMAGE_FLAG_LINEAR)
        | on(p.opaque, IMAGE_FLAG_OPAQUE)
}

/// Collects an outline into a [`Path`], from font units with y up.
pub struct PathSink<'a> {
    pub path: &'a mut Path,
    pub k: f64,
    pub slant: f64,
    pub x: f64,
    pub y: f64,
}

impl PathSink<'_> {
    fn at(&self, x: f32, y: f32) -> Point {
        let (x, y) = (f64::from(x), f64::from(y));
        Point::new(self.x + (x + y * self.slant) * self.k, self.y - y * self.k)
    }
}

impl OutlineSink for PathSink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.0.push(PathEl::Move(self.at(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.0.push(PathEl::Line(self.at(x, y)));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.0.push(PathEl::Quad(self.at(cx, cy), self.at(x, y)));
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.path.0.push(PathEl::Cubic(self.at(ax, ay), self.at(bx, by), self.at(x, y)));
    }
    fn close(&mut self) {
        self.path.0.push(PathEl::Close);
    }
}

fn add_rect(path: &mut Path, r: Rect) {
    let p = |x, y| Point::new(x, y);
    path.0.extend([
        PathEl::Move(p(r.x, r.y)),
        PathEl::Line(p(r.right(), r.y)),
        PathEl::Line(p(r.right(), r.bottom())),
        PathEl::Line(p(r.x, r.bottom())),
        PathEl::Close,
    ]);
}

fn path_of(all: &mut Vec<(Path, Color)>, color: Color) -> &mut Path {
    let i = all.iter().position(|(_, c)| *c == color).unwrap_or_else(|| {
        all.push((Path::default(), color));
        all.len() - 1
    });
    &mut all[i].0
}

/// The outlines of the glyphs, a path for each colour.
fn glyph_paths(l: &Layout, origin: Point, render: TextRender, inks: Inks<'_>) -> Vec<(Path, Color)> {
    let mut out = Vec::new();
    for (i, line) in l.lines.iter().enumerate() {
        let s = l.text_of(i);
        for p in l.pieces_of(i) {
            let run = &s.runs[p.run as usize];
            let (face, span) = (&*run.face, s.span(run));
            let (own, rise) = span.map_or((None, 0.0), |s| (s.color, f64::from(s.rise)));
            l.clusters(i, p, |c, left, _| {
                for g in l.glyphs(i, c) {
                    let path = path_of(&mut out, inks.at(l.byte(i, c), own));
                    let sink = PathSink {
                        path,
                        k: f64::from(face.size / face.units_per_em),
                        slant: face.slant().into(),
                        x: origin.x + line.rect.x + f64::from(left) / UNIT + f64::from(g.x),
                        y: origin.y + line.baseline - rise + f64::from(g.y),
                    };
                    draw_glyph(face, g.id, render, sink);
                }
            });
        }
    }
    out
}

pub fn glyph_path(l: &Layout, origin: Point) -> Path {
    glyph_paths(l, origin, TextRender::Qt, Inks::One(Color::TRANSPARENT)).pop().map(|p| p.0).unwrap_or_default()
}

/// Thickens the outline from `from` on by `radius` to each side, upwards from the baseline. Rune draws a face without a
/// bold of its own this way, as CoreGraphics does.
fn embolden(path: &mut Path, from: usize, radius: f32) {
    let mut outline = path.0.split_off(from);
    // It goes by the way the contours turn.
    if area(&outline) > 0.0 {
        outline = reversed(&outline);
    }
    let up = |p: Point| [p.x, -p.y];
    let mut d = Dilator { out: Vec::new(), cur: [0.0; 2], first: [0.0; 2], started: false, dx: radius, dy: radius };
    for e in &outline {
        match *e {
            PathEl::Move(p) => {
                d.close();
                (d.cur, d.first) = (up(p), up(p));
            }
            PathEl::Line(p) => d.emit(up(p), None),
            PathEl::Quad(a, p) => d.cubic(cubic_of(d.cur, up(a), up(p))),
            PathEl::Cubic(a, b, p) => d.cubic([d.cur, up(a), up(b), up(p)]),
            PathEl::Close => d.close(),
        }
    }
    d.close();
    let down = |[x, y]: [f64; 2]| Point::new(x, -y);
    path.0.extend(d.out.into_iter().map(|c| match c {
        Cmd::Move(p) => PathEl::Move(down(p)),
        Cmd::Line(p) => PathEl::Line(down(p)),
        Cmd::Quad(a, p) => PathEl::Quad(down(a), down(p)),
        Cmd::Cubic(a, b, p) => PathEl::Cubic(down(a), down(b), down(p)),
        Cmd::Close => PathEl::Close,
    }));
}

fn end_of(e: &PathEl) -> Option<Point> {
    match *e {
        PathEl::Move(p) | PathEl::Line(p) | PathEl::Quad(_, p) | PathEl::Cubic(_, _, p) => Some(p),
        PathEl::Close => None,
    }
}

/// Twice what a path encloses, its curves by their control points. The sign tells which way it turns.
fn area(path: &[PathEl]) -> f64 {
    let (mut sum, mut at, mut start) = (0.0, Point::default(), Point::default());
    let mut to = |at: &mut Point, p: Point| {
        sum += at.x * p.y - p.x * at.y;
        *at = p;
    };
    for e in path {
        match *e {
            PathEl::Move(p) => {
                to(&mut at, start);
                (at, start) = (p, p);
            }
            PathEl::Line(p) => to(&mut at, p),
            PathEl::Quad(a, p) => [a, p].into_iter().for_each(|p| to(&mut at, p)),
            PathEl::Cubic(a, b, p) => [a, b, p].into_iter().for_each(|p| to(&mut at, p)),
            PathEl::Close => to(&mut at, start),
        }
    }
    to(&mut at, start);
    sum
}

/// Each contour of `path` the other way round.
fn reversed(path: &[PathEl]) -> Vec<PathEl> {
    let mut out = Vec::with_capacity(path.len());
    for contour in path.chunk_by(|_, next| !matches!(next, PathEl::Move(_))) {
        let drawn: Vec<&PathEl> = contour.iter().filter(|e| !matches!(e, PathEl::Close)).collect();
        let Some(last) = drawn.last().and_then(|e| end_of(e)) else { continue };
        out.push(PathEl::Move(last));
        for pair in drawn.windows(2).rev() {
            let Some(to) = end_of(pair[0]) else { continue };
            out.push(match *pair[1] {
                PathEl::Quad(a, _) => PathEl::Quad(a, to),
                PathEl::Cubic(a, b, _) => PathEl::Cubic(b, a, to),
                _ => PathEl::Line(to),
            });
        }
        out.push(PathEl::Close);
    }
    out
}

/// What [`Painter::emit`] draws, back to front, as paths to fill by the non-zero rule.
pub fn outline_path(l: &Layout, cmd: &TextCmd) -> Vec<(Path, Color)> {
    let moved = |r: Rect| Rect::new(r.x + cmd.origin.x, r.y + cmd.origin.y, r.w, r.h);
    let mut out = Vec::new();
    for (r, color) in l.backgrounds(0..l.lines.len()) {
        add_rect(path_of(&mut out, color), moved(r));
    }
    if let Some((range, _, back)) = &cmd.selection {
        let mut path = Path::default();
        for r in dux_scene::TextLayout::range_rects(l, range.clone()) {
            add_rect(&mut path, moved(r));
        }
        out.push((path, *back));
    }
    let (copies, color) = shifts(cmd.style);
    for (dx, dy) in copies {
        out.extend(glyph_paths(l, Point::new(cmd.origin.x + dx, cmd.origin.y + dy), cmd.render, Inks::One(color)));
    }
    let mut lines = Vec::new();
    decorations(l, 0..l.lines.len(), |r, own| add_rect(path_of(&mut lines, own.unwrap_or(cmd.color)), moved(r)));
    out.append(&mut lines);
    out.extend(glyph_paths(l, cmd.origin, cmd.render, Inks::Of(cmd)));
    out.retain(|(path, _)| !path.0.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::qt_phase;

    #[test]
    fn native_glyphs_stand_where_qt_draws_them() {
        // Read off Qt 6.12's pictures on macOS: size, pen in 64ths of a pixel, where the glyph is drawn.
        let seen = [
            (7.0, 10, 0.0),
            (7.0, 13, 0.2),
            (7.0, 25, 0.4),
            (7.0, 46, 0.4),
            (7.0, 52, 0.6),
            (10.0, 14, 0.0),
            (10.0, 15, 0.25),
            (10.0, 63, 1.0),
            (11.0, 31, 0.5),
            (11.0, 47, 0.75),
            (12.0, 41, 0.0),
            (12.0, 42, 2.0 / 3.0),
            (16.0, 40, 0.0),
            (16.0, 62, 2.0 / 3.0),
            (16.0, 63, 1.0),
            (18.0, 30, 0.0),
            (18.0, 31, 0.5),
            (18.0, 63, 1.0),
        ];
        for (ppem, pen, at) in seen {
            let got = qt_phase(3.0 + f64::from(pen) / 64.0, ppem);
            assert!((got - 3.0 - at).abs() < 1e-6, "{ppem} px, pen at {pen}/64: {got}");
        }
    }
}
