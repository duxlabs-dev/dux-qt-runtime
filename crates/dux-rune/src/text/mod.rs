//! The text engine: Qt's text layout over Rune's fonts, shaper and glyph atlas.
//!
//! Text is shaped once and broken into lines for each width. Both results are cached, and asking again for either
//! costs a hash lookup.

#[cfg(feature = "delegate-profile")]
thread_local! {
    pub static SHAPES: Cell<usize> = const { Cell::new(0) };
}

mod again;
use again::Repeated;
pub(crate) mod cache;
mod emit;
mod far;
mod fills;
mod fonts;
mod fringe;
mod grey;
mod installed;
mod layout;
#[cfg(feature = "native")]
mod native;
#[cfg(feature = "native")]
pub use native::Residency;
mod room;
mod shape;
mod spaces;
mod stretch;
#[cfg(test)]
mod tests;
mod words;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hasher;
use std::ops::Range;
use std::path::{Path as FsPath, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use dux_scene::{
    Affine, Color, FontInfo, FontMetrics, FontSpec, LineHeight, MakeRequest, Path, Point, Rect, Size, TextCmd,
    TextEngine, TextLayout, TextRequest, TextSpan, TextStyleEffect,
};
use rune_paint::Instance;
use rune_paint::atlas::GlyphAtlas;
#[cfg(test)]
use rune_text::FontSmoothing;
use rune_text::fonts::blob::FontBlob;

use cache::{Cache, Fx, hash_of};
use far::{Far, Of, Paragraph};
use fonts::{Font, Fonts, Rules, px};
use layout::Layout;
use shape::{Run, Shaped, Spans, hash_font};

pub(crate) use cache::FxMap;
pub(crate) use emit::KIND_FRINGED;
pub use emit::PlaceImage;
#[cfg(target_os = "macos")]
pub(crate) use emit::qt_themed;
pub(crate) use fills::Pages;
pub(crate) use fringe::{Fringes, Generation};
pub use installed::warm_up;

/// Bytes kept of shaped text and of layouts that no item has any more, in each of a cache's two generations. A popup
/// that opens again finds its texts there.
const SPARE_BYTES: usize = 128 << 10;
/// Frames between sweeps of the caches.
const SWEEP: u32 = 64;

/// How many lines are kept together once they are drawn, and from how many bytes on that is worth it.
const BLOCK: usize = 4;
const WORTH: usize = 64;

/// Where Qt's font metrics have tab stops.
const TAB_STOP: f64 = 80.0;

/// What makes layouts.
pub struct Maker {
    fonts: RefCell<Fonts>,
    shaped: RefCell<Cache<Shaped>>,
    layouts: RefCell<Cache<Layout>>,
    /// Of paragraphs, by the number each has.
    near: RefCell<Cache<Layout>>,
    names: Cell<u64>,
    /// The paragraphs there are. Many of a text's lines are empty, or no more than a brace.
    far: RefCell<Cache<Far>>,
}

pub struct RuneText {
    #[cfg(feature = "native")]
    native: std::cell::OnceCell<Box<native::Pool>>,
    #[cfg(feature = "native")]
    images: std::cell::OnceCell<Rc<RefCell<rune_image::pixels::ImageAtlas>>>,
    maker: Rc<Maker>,
    frames: Cell<u32>,
    painter: RefCell<emit::Painter>,
    relit: Cell<bool>,
    /// The families of the files added.
    files: RefCell<HashMap<(PathBuf, SystemTime, u64), Vec<String>>>,
}

impl std::ops::Deref for RuneText {
    type Target = Maker;

    fn deref(&self) -> &Maker {
        &self.maker
    }
}

impl Default for RuneText {
    fn default() -> Self {
        Self::new()
    }
}

fn hash_request(r: &TextRequest, font: u64) -> u64 {
    let mut h = Fx::default();
    h.write(r.text.as_bytes());
    h.write_u64(font);
    let size = |v: Option<f64>| v.map_or(u64::MAX, f64::to_bits);
    h.write_u64(size(r.width));
    h.write_u64(size(r.height));
    h.write_usize(r.max_lines.unwrap_or(usize::MAX));
    h.write_u64(
        r.wrap as u64
            | (r.elide as u64) << 8
            | (r.align as u64) << 16
            | u64::from(r.integer_metrics) << 24
            | u64::from(r.document) << 25
            | u64::from(r.leading) << 26,
    );
    let (kind, v) = match r.line_height {
        LineHeight::Proportional(v) => (0, v),
        LineHeight::Fixed(v) => (1, v),
        LineHeight::Minimum(v) => (2, v),
        LineHeight::Distance(v) => (3, v),
    };
    h.write_u64(kind);
    h.write_u64(v.to_bits());
    h.write_u64(r.indent.to_bits());
    h.write_u64(r.tab_stop.to_bits());
    h.write_u64(r.scale.to_bits());
    hash_spans(&mut h, &r.spans);
    h.finish()
}

fn hash_spans(h: &mut Fx, spans: &[TextSpan]) {
    let color = |h: &mut Fx, c: Option<Color>| {
        for v in c.map_or([f32::NAN; 4], |c| [c.r, c.g, c.b, c.a]) {
            h.write_u32(v.to_bits());
        }
    };
    h.write_usize(spans.len());
    for s in spans {
        h.write_usize(s.range.start);
        h.write_usize(s.range.end);
        h.write_u64(hash_font(&s.font));
        color(h, s.color);
        color(h, s.background);
        h.write(s.link.as_deref().unwrap_or("\0").as_bytes());
        h.write_u32(s.rise.to_bits());
        let size = s.object.unwrap_or(Size::new(-1.0, -1.0));
        h.write_u64(size.w.to_bits());
        h.write_u64(size.h.to_bits());
    }
}

impl Maker {
    fn font(&self, spec: &FontSpec) -> Rc<Font> {
        self.fonts.borrow_mut().font(spec)
    }

    fn shape(&self, text: &str, shared: Option<&Rc<str>>, font: &Rc<Font>, spans: &[TextSpan]) -> Rc<Shaped> {
        let hash = if spans.is_empty() {
            hash_of((text, font.hash))
        } else {
            let mut h = Fx::default();
            hash_spans(&mut h, spans);
            hash_of((text, font.hash, h.finish()))
        };
        let mut cache = self.shaped.borrow_mut();
        if let Some(s) = cache.get(hash, |s| s.is_of(text, font.hash, spans)) {
            return s;
        }
        let text = shared.cloned().unwrap_or_else(|| text.into());
        let spans = self.spans(spans);
        #[cfg(feature = "delegate-profile")]
        SHAPES.with(|s| s.set(s.get() + 1));
        let s = Rc::new(shape::shape(&mut self.fonts.borrow_mut(), text, font, spans));
        cache.insert(hash, &s);
        s
    }

    /// A paragraph that is looked at.
    fn keep_near(&self, id: u64, l: Layout) -> Rc<Layout> {
        let l = Rc::new(l);
        self.near.borrow_mut().insert(id, &l);
        l
    }

    /// Without the letters kept for other layouts.
    fn lay_out_once(&self, text: &Rc<str>, how: &TextRequest) -> Layout {
        let (font, spans) = (self.font(&how.font), self.spans(&how.spans));
        let shaped = shape::shape(&mut self.fonts.borrow_mut(), text.clone(), &font, spans);
        self.lay_out(Rc::new(shaped), how)
    }

    fn spans(&self, spans: &[TextSpan]) -> Spans {
        Spans { list: spans.into(), fonts: spans.iter().map(|s| self.font(&s.font)).collect() }
    }

    fn lay_out(&self, shaped: Rc<Shaped>, request: &TextRequest) -> Layout {
        let font = shaped.font.clone();
        Layout::new(shaped, request, &|text, spans| self.shape(&text, None, &font, &spans))
    }
}

impl RuneText {
    pub fn new() -> Self {
        Self::with_rules(Rules::HERE)
    }

    fn with_rules(rules: Rules) -> Self {
        Self {
            #[cfg(feature = "native")]
            native: Default::default(),
            #[cfg(feature = "native")]
            images: Default::default(),
            maker: Rc::new(Maker {
                fonts: RefCell::new(Fonts::new(rules)),
                shaped: RefCell::new(Cache::new(SPARE_BYTES, Shaped::weight)),
                layouts: RefCell::new(Cache::new(SPARE_BYTES, Layout::weight)),
                near: RefCell::new(Cache::new(far::NEAR_BYTES, Layout::weight)),
                names: Cell::new(0),
                // Keeps none that nobody else does.
                far: RefCell::new(Cache::new(0, |_| 1)),
            }),
            frames: Cell::new(0),
            painter: RefCell::new(emit::Painter::new(rules)),
            relit: Cell::new(false),
            files: RefCell::default(),
        }
    }

    fn add(&self, data: FontBlob) -> Result<Vec<String>, String> {
        #[cfg(feature = "native")]
        let notify = self.native.get().map(|pool| (pool, data.clone()));
        let names = self.fonts.borrow_mut().add(data)?;
        #[cfg(feature = "native")]
        if let Some((pool, bytes)) = notify {
            let (gone, again) = self.fonts.borrow().outdone_blobs(&names);
            pool.font(bytes, &gone, again);
        }
        // A new family can be the one a cached text asked for and didn't get.
        self.shaped.borrow_mut().clear();
        self.layouts.borrow_mut().clear();
        self.near.borrow_mut().clear();
        self.far.borrow_mut().clear();
        Ok(names)
    }

    fn one_line(&self, text: &str, spec: &FontSpec) -> Layout {
        let shaped = self.shape(text, None, &self.font(spec), &[]);
        self.lay_out(shaped, &TextRequest::new("", FontSpec::default()))
    }

    /// Adds the instances of `cmd`, back to front: selection, decorations and glyphs. `transform` maps the command's
    /// space to device pixels, which `clip` (left, top, right, bottom) is in.
    /// Masks land in the atlas, so upload it after. Gives false, and adds nothing, when `transform` does more than move
    /// and scale evenly: [`RuneText::outline_path`] is for those.
    #[must_use]
    pub fn emit(
        &self,
        cmd: &TextCmd,
        transform: Affine,
        clip: [f32; 4],
        opacity: f32,
        out: &mut Vec<Instance>,
    ) -> bool {
        self.emit_lines(cmd, 0..usize::MAX, transform, clip, opacity, out)
    }

    /// The same for some of the lines.
    pub(crate) fn emit_lines(
        &self,
        cmd: &TextCmd,
        lines: Range<usize>,
        transform: Affine,
        clip: [f32; 4],
        opacity: f32,
        out: &mut Vec<Instance>,
    ) -> bool {
        let Some(at) = emit::uniform(transform) else { return false };
        let l = Of::layout(&cmd.layout);
        let lines = lines.start..lines.end.min(l.lines.len());
        self.painter.borrow_mut().emit(&l, lines, cmd, at, clip, opacity, out);
        true
    }

    /// How many blocks of lines there are to keep apart from each other. None in a text that is as quickly drawn anew.
    pub(crate) fn blocks(&self, cmd: &TextCmd) -> usize {
        let l = Of::layout(&cmd.layout);
        let plain = cmd.selection.is_none() && cmd.style == TextStyleEffect::Normal && l.shaped.text.len() >= WORTH;
        if plain { l.lines.len().div_ceil(BLOCK) } else { 0 }
    }

    /// The lines of a block, and the box they are drawn in.
    pub(crate) fn block(&self, cmd: &TextCmd, number: usize) -> (Range<usize>, Rect) {
        let l = Of::layout(&cmd.layout);
        let lines = number * BLOCK..((number + 1) * BLOCK).min(l.lines.len());
        // As far as letters can pass their line.
        let past = |i: usize| l.lines[i].rect.h + l.rows[i].height;
        let (first, last, ink) = (lines.start, lines.end - 1, TextLayout::ink(&*l));
        let (top, bottom) = (l.lines[first].rect.y - past(first), l.lines[last].rect.bottom() + past(last));
        let (left, right) = (ink.x.min(0.0), ink.right().max(l.size.w));
        (lines, Rect::new(left + cmd.origin.x, top + cmd.origin.y, right - left, bottom - top))
    }

    /// The scale whose masks to stretch for `cmd` in `scale`, while that changes from paint to paint.
    pub(crate) fn stretched_from(&self, cmd: &TextCmd, scale: f64, window: f64) -> Option<f64> {
        self.painter.borrow_mut().stretched_from(&Of::layout(&cmd.layout), scale, window)
    }

    /// As [`RuneText::emit`], from the masks of scale `from`. `transform` must be one that it takes.
    pub(crate) fn emit_stretched(
        &self,
        cmd: &TextCmd,
        (transform, from): (Affine, f64),
        clip: [f32; 4],
        opacity: f32,
        out: &mut Vec<Instance>,
    ) {
        let at = emit::uniform(transform).expect("a uniform scale");
        self.painter.borrow_mut().emit_stretched(&Of::layout(&cmd.layout), cmd, (at, from), clip, opacity, out);
    }

    /// A number for the glyphs of `cmd`, whatever their size and place.
    pub(crate) fn looks(&self, cmd: &TextCmd) -> u64 {
        Of::layout(&cmd.layout).looks()
    }

    /// Whether the last frame stretched a text, which takes another one to be drawn as it should.
    pub(crate) fn restless(&self) -> bool {
        self.painter.borrow().restless
    }

    /// How many masks of glyphs there are.
    #[cfg(test)]
    pub(crate) fn masks(&self) -> usize {
        let p = self.painter.borrow();
        p.atlas.glyph_entries() + p.fringes.masks()
    }

    /// As [`RuneText::emit`], but only for a text drawn before, straight to what is uploaded.
    pub(crate) fn repeat(
        &self,
        cmd: &TextCmd,
        transform: Affine,
        clip: ([f32; 4], u32),
        opacity: f32,
        out: &mut Vec<crate::render::Glyph>,
    ) -> Option<Repeated> {
        let at = emit::uniform(transform)?;
        self.painter.borrow_mut().repeat(&Of::layout(&cmd.layout), cmd, at, clip, opacity, out)
    }

    pub(crate) fn has_bitmap_glyphs(&self, cmd: &TextCmd) -> bool {
        let l = Of::layout(&cmd.layout);
        (0..l.lines.len()).any(|i| {
            let s = l.text_of(i);
            l.pieces_of(i).iter().any(|piece| !s.runs[piece.run as usize].face.has_outlines())
        })
    }

    /// What `cmd` draws as paths in its own space, back to front, to fill by the non-zero rule. Colour glyphs have
    /// no outline and are left out.
    pub fn outline_path(&self, cmd: &TextCmd) -> Vec<(Path, Color)> {
        emit::outline_path(&Of::layout(&cmd.layout), cmd)
    }

    /// Call before a frame's first [`RuneText::emit`]. Instances from earlier frames keep their place only in the
    /// atlas pages with a bit in `pinned`.
    pub fn begin_frame(&self, pinned: u32) {
        self.frames.set(self.frames.get().wrapping_add(1));
        if self.frames.get().is_multiple_of(SWEEP) {
            self.shaped.borrow_mut().sweep();
            self.layouts.borrow_mut().sweep();
            self.near.borrow_mut().sweep();
            self.far.borrow_mut().sweep();
        }
        #[cfg(feature = "native")]
        let pinned = pinned | self.native.get().map_or(0, |pool| pool.pinned());
        self.painter.borrow_mut().begin_frame(pinned);
    }

    /// Lends the glyph atlas to the renderer, which uploads what changed in it.
    pub fn with_atlas(&self, f: &mut dyn FnMut(&mut dyn GlyphAtlas)) {
        let atlas = &mut self.painter.borrow_mut().atlas;
        fills::fill(atlas);
        f(atlas);
    }

    /// The glyphs there are, once all are filled. `None` while some wait to be uploaded.
    pub(crate) fn pages(&self) -> Option<Pages> {
        let atlas = &mut self.painter.borrow_mut().atlas;
        fills::fill(atlas);
        fills::pages(atlas)
    }

    /// Colour glyphs, such as emoji, are images: `place` puts one in the renderer's image atlas. Without it they
    /// don't draw. It must not call back into this engine.
    pub fn set_image_placer(&self, place: PlaceImage) {
        self.painter.borrow_mut().images = Some(place);
    }

    /// Between paints: shrinks what is kept to what shows. Whether the fringed glyphs start over.
    pub(crate) fn rest(&self) -> bool {
        self.fonts.borrow().rest();
        self.near.borrow_mut().clear();
        let mut p = self.painter.borrow_mut();
        p.atlas.trim_unused();
        p.greys.rest();
        p.fringes.rest()
    }

    /// The glyphs that instances of [`KIND_FRINGED`] sample.
    pub(crate) fn fringes(&self) -> std::cell::RefMut<'_, Fringes> {
        std::cell::RefMut::map(self.painter.borrow_mut(), |p| &mut p.fringes)
    }

    /// Whether the system looks dark, where native text is heavier by CoreText's rules.
    pub fn set_dark(&self, dark: bool) {
        self.relit.set(self.painter.borrow_mut().set_dark(dark) | self.relit.get());
    }

    /// The textures its glyphs were in are gone.
    pub(crate) fn start_over(&self) {
        let mut p = self.painter.borrow_mut();
        p.atlas = rune_text_raster::atlas::Atlas::new();
        p.fringes = Fringes::default();
        p.greys = Default::default();
    }

    /// To call between frames. Whether instances from earlier ones have lost their places in the atlas.
    pub(crate) fn clear_out(&self) -> bool {
        self.painter.borrow_mut().clear_out()
    }

    /// Whether what was made of text before is out of date.
    pub(crate) fn take_relit(&self) -> bool {
        self.relit.take()
    }

    #[cfg(test)]
    fn set_smoothing(&self, mode: FontSmoothing) {
        self.painter.borrow_mut().set_smoothing(mode);
    }

    /// Layouts and shaped texts that are in use or spare.
    #[cfg(test)]
    fn cached(&self) -> (usize, usize) {
        (self.layouts.borrow().len(), self.shaped.borrow().len())
    }
}

impl TextEngine for RuneText {
    fn layout(&self, request: &TextRequest) -> Rc<dyn TextLayout> {
        let font = hash_font(&request.font);
        let hash = hash_request(request, font);
        let mut cache = self.layouts.borrow_mut();
        if let Some(l) = cache.get(hash, |l| l.is_of(request, font)) {
            return l;
        }
        let shaped = self.shape(&request.text, Some(&request.text), &self.font(&request.font), &request.spans);
        let layout = Rc::new(self.lay_out(shaped, request));
        cache.insert(hash, &layout);
        layout
    }

    fn paragraph(&self, text: Rc<str>, how: &Rc<TextRequest>) -> Rc<dyn TextLayout> {
        if text.len() > far::LONGEST {
            return self.layout(&TextRequest { text, ..(**how).clone() });
        }
        let hash = hash_of((&*text, Rc::as_ptr(how).addr()));
        if let Some(f) = self.far.borrow_mut().get(hash, |f| f.is_of(&text, how)) {
            return f;
        }
        let l = self.lay_out_once(&text, how);
        let f = Rc::new(Far::new(&self.maker, Paragraph::Plain(text, how.clone()), l));
        self.far.borrow_mut().insert(hash, &f);
        f
    }

    fn formatted(&self, make: Rc<MakeRequest>) -> Rc<dyn TextLayout> {
        let how = make(&|font| self.metrics(font));
        if how.text.len() > far::LONGEST {
            return self.layout(&how);
        }
        let l = self.lay_out_once(&how.text, &how);
        Rc::new(Far::new(&self.maker, Paragraph::Formatted(make), l))
    }

    fn metrics(&self, font: &FontSpec) -> FontMetrics {
        self.font(font).metrics
    }

    fn advance(&self, text: &str, font: &FontSpec) -> f64 {
        let font = self.font(font);
        let s = self.shape(text, None, &font, &[]);
        if s.tabs { layout::advance(&s, TAB_STOP) } else { px(s.width(0..s.len())) }
    }

    fn tight_bounds(&self, text: &str, font: &FontSpec) -> Rect {
        let l = self.one_line(text, font);
        let r = match self.fonts.borrow().rules {
            Rules::FreeType => l.ink(),
            Rules::CoreText => l.coretext_ink(),
        };
        Rect::new(r.x, r.y - l.lines[0].baseline, r.w, r.h)
    }

    /// From the ink of the first letter that has any to that of the last glyph, even of a space.
    fn bounds(&self, text: &str, font: &FontSpec) -> Option<Rect> {
        let font = self.font(font);
        if font.face.as_ref()?.rules() != Rules::CoreText {
            return None;
        }
        let s = self.shape(text, None, &font, &[]);
        let glyphs = |r: &Run| r.clusters.clone().flat_map(|c| s.glyphs(c)).map(|g| g.id).collect::<Vec<_>>();
        let inked = |r: &Run| glyphs(r).into_iter().find(|&g| r.face.bounds(g).is_some()).map(|g| r.face.bearings(g).0);
        let left = s.runs.iter().find_map(inked).unwrap_or(0);
        // Qt measures the end of a line as a space.
        let last = |r: &Run| if text.ends_with('\n') { r.face.glyph_of(' ') } else { glyphs(r).last().copied() };
        let right = s.runs.last().and_then(|r| Some(r.face.bearings(last(r)?).1)).unwrap_or(0);
        let m = font.metrics;
        Some(Rect::new(px(left), -m.ascent, px(s.width(0..s.len()) - left - right).max(0.0), m.height))
    }

    fn info(&self, font: &FontSpec) -> FontInfo {
        let font = self.font(font);
        let fonts = self.fonts.borrow();
        if fonts.rules == Rules::CoreText {
            return fonts.info(&font);
        }
        FontInfo {
            family: font.family.clone(),
            style: Fonts::style_name(&font),
            weight: font.spec.weight,
            bold: font.spec.weight > 400,
            italic: font.spec.italic,
        }
    }

    fn outline(&self, text: &str, font: &FontSpec) -> Path {
        let l = self.one_line(text, font);
        emit::glyph_path(&l, Point::new(0.0, -l.lines[0].baseline))
    }

    fn add_font_file(&self, path: &FsPath) -> Result<Vec<String>, String> {
        let file = || {
            let file = std::fs::File::open(path)?;
            let m = file.metadata()?;
            Ok(((path.to_owned(), m.modified()?, m.len()), file))
        };
        let (key, file) = file().map_err(|e: std::io::Error| format!("{}: {e}", path.display()))?;
        // A config that loads again asks for the same files.
        if let Some(names) = self.files.borrow().get(&key) {
            return Ok(names.clone());
        }
        let data = crate::map::map(&file).map_err(|e| format!("{}: {e}", path.display()))?;
        let names = self.add(FontBlob::new(Arc::new(data))).map_err(|e| format!("{}: {e}", path.display()))?;
        self.files.borrow_mut().insert(key, names.clone());
        Ok(names)
    }

    fn families(&self) -> Vec<String> {
        self.fonts.borrow().families()
    }

    fn resolve_family(&self, font: &FontSpec) -> String {
        self.font(font).family.clone()
    }

    fn epoch(&self) -> u64 {
        self.fonts.borrow().epoch
    }
}
