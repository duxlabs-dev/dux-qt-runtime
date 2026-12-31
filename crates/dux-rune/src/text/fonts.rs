//! Which font a [`FontSpec`] gets, and its measures.
//!
//! Fonts the app registers are matched here, by Qt's rules, and each goes to Rune's collection under a name of its
//! own, so Rune's CSS matching has nothing left to choose. Installed fonts load and match in Rune, by name.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use dux_scene::{FontInfo, FontMetrics, FontSpec, Hinting, TextRender, whole_pixels};
use rune_core::tok::TextStyle;
use rune_font::aat::Trak;
use rune_font::{F2Dot14, FontRef, GlyphId, GlyphScratch, OutlineSink, ScaledMetrics, Tag};
use rune_text::engine::{EngineScratch, FamilyStack, Feature, Variation};
use rune_text::fonts::blob::{FontBlob, FontData};
use rune_text::fonts::collection::{Charmap, CharmapIndex, FaceInfo, FamilyId, FontInfoOverride};
use rune_text::fonts::locale::{Attributes, FallbackKey, FontStyle, FontWeight, FontWidth, Script};
use rune_text::fonts::script_fonts::is_cjk_common_char;
use rune_text::fonts::system_fonts::coverage::FamilyCoverage;
use rune_text::fonts::system_fonts::needs_no_font;
use rune_text::fonts::{FontState, fallback};

use super::cache::{Cache, FxMap, hash_of};
use super::installed;
use super::shape::hash_font;
use super::spaces::{self, Edges};
use super::words::Words;

/// Qt measures text in 1/64 px.
pub const UNIT: f64 = 64.0;

pub fn to_units(v: f64) -> i32 {
    (v * UNIT).round() as i32
}

pub fn px(u: i32) -> f64 {
    f64::from(u) / UNIT
}

/// Font units scale to 1/64 px toward zero.
pub fn fixed(v: f32) -> i32 {
    // The nudge undoes the error of `f32` where the value is exact.
    (f64::from(v) * UNIT + 1e-3_f64.copysign(v.into())) as i32
}

/// Whose text Qt's looks like: it leaves glyphs and measures to the system's text library, and each has its own ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    FreeType,
    /// macOS. A font's optical size follows the size it is set in, and a named instance of a variable font counts as a
    /// face. Kerning stays that of the default instance, since Qt's shaper isn't told of another.
    CoreText,
}

impl Rules {
    pub const HERE: Self = if cfg!(target_vendor = "apple") { Self::CoreText } else { Self::FreeType };

    /// Degrees a face without an italic leans.
    pub fn lean(self) -> u8 {
        match self {
            Self::FreeType => 12,
            Self::CoreText => 14,
        }
    }
}

/// What Qt calls the system's interface font on macOS, and Rune.
const SYSTEM: (&str, &str) = (".AppleSystemUIFont", ".SF NS");
/// The weights of the interface font's named instances, from 100 to 900.
const SYSTEM_WEIGHTS: [f32; 9] = [30.925, 110.725, 274.315, 400.0, 510.0, 590.0, 700.0, 860.0, 1000.0];
const SYSTEM_STYLES: [&str; 9] =
    ["UltraLight", "Thin", "Light", "Regular", "Medium", "Semibold", "Bold", "Heavy", "Black"];

/// Which of [`SYSTEM_WEIGHTS`] and [`SYSTEM_STYLES`] a weight gets.
fn system_step(weight: u16) -> usize {
    (usize::from(weight) + 50).clamp(100, 900) / 100 - 1
}

/// What draws Chinese and Japanese beside it, in lines as high as its own.
const CHINESE: &str = "PingFang UI";
/// The interface font's ascent and descent.
const SYSTEM_LINE: [f32; 2] = [1980.0 / 2048.0, 432.0 / 2048.0];
const OPSZ: Tag = Tag::new(*b"opsz");
const WGHT: Tag = Tag::new(*b"wght");
const TRAK: Tag = Tag::new(*b"trak");

/// The weight Qt takes a face of the CSS weight `w` to have on macOS, where it reads it off CoreText's scale.
fn coretext_weight(w: f32) -> f32 {
    match w {
        ..150.0 => 200.0,
        ..350.0 => 300.0,
        750.0.. => 900.0,
        _ => (w / 100.0).round() * 100.0,
    }
}

/// Qt draws a face bold itself from this weight on, when the face isn't.
const BOLD: u16 = 700;
/// Faces from this weight on count as bold already.
const BOLD_FACE: f32 = 600.0;

type Axes = Vec<(Tag, f32)>;

struct OwnFace {
    id: FamilyId,
    /// Of the file, by its blob's number.
    blob: u64,
    style: String,
    /// The instance of a variable font it stands for.
    instance: Axes,
    weight: f32,
    italic: bool,
    width: f32,
    weights: Option<(f32, f32)>,
}

struct OwnFamily {
    name: String,
    faces: Vec<OwnFace>,
}

/// What a `trak` table adds to each glyph at a size, under CoreText's rules.
#[derive(Clone, Copy, Debug, Default)]
struct Tracking {
    /// By CoreText, in pixels, as part of the advance.
    advance: f32,
    /// By Qt's shaper, once more, in [`UNIT`]s.
    again: i32,
    /// By this engine's shaper, in font units.
    shaped: f32,
}

/// A face at a size and variation: what glyphs are measured and drawn with.
#[derive(Debug)]
pub struct Face {
    pub data: FontData,
    pub size: f32,
    pub coords: Vec<i16>,
    pub coords_key: u64,
    /// The shapes `TextRender::Qt` draws, where they aren't those at `coords`. Qt takes them from the font at another
    /// size, to scale them.
    pub scaled: Option<(Vec<i16>, u64)>,
    pub oblique: bool,
    pub bold: bool,
    /// In [`UNIT`]s.
    pub ascent: i32,
    pub descent: i32,
    pub leading: i32,
    pub units_per_em: f32,
    rules: Rules,
    /// Not for a font of bitmaps, nor for one whose outlines only CoreText can read, as Apple's Chinese ones.
    outlines: bool,
    tracking: Tracking,
    strike: Option<Strike>,
    advances: RefCell<FxMap<u32, f32>>,
    overhangs: RefCell<FxMap<u32, i32>>,
    /// Of the glyphs alone, in pixels and in [`UNIT`]s.
    exact: RefCell<FxMap<u32, (f32, i32)>>,
    boxes: RefCell<FxMap<u32, Option<[f32; 4]>>>,
}

/// How a font of colour bitmaps is set. FreeType has the one size it comes in, which Qt scales so that its line is as
/// high as the font's size, while Rune scales its em to that.
#[derive(Debug)]
struct Strike {
    index: u32,
    scale: f32,
    ascent: f32,
    descent: f32,
    /// The size Rune draws it as large at.
    size: f32,
    /// The advance of every glyph that has one, if not the bitmap's.
    advance: Option<f32>,
    /// See [`Face::bitmap_offset`].
    offset: [f32; 2],
}

impl Strike {
    /// Apple's emoji under CoreText, which draws small ones larger and spaces them in whole pixels.
    fn apple(data: &FontData, size: f32) -> Option<Self> {
        let sbix = Tag::new(*b"sbix");
        font_ref(data)?.table_data(sbix)?;
        // The file's second font is the one for interfaces, with measures of its own.
        let ui = FontRef::from_index(data.data.data(), 1).or_else(|_| FontRef::from_index(data.data.data(), 0)).ok()?;
        let hhea = ui.hhea().ok()?;
        let em = f32::from(ui.head().ok()?.units_per_em.max(1));
        let track = ui.table_data(TRAK).and_then(|t| Trak::parse(t).ok()).map_or(0.0, |t| t.horizontal_tracking(size));
        let drawn = match size {
            ..16.0 => size * 1.25,
            ..24.0 => 12.0 + size / 2.0,
            _ => size,
        };
        Some(Self {
            index: 0,
            scale: 1.0,
            ascent: f32::from(hhea.ascender) * size / em,
            descent: -f32::from(hhea.descender) * size / em,
            size: drawn,
            advance: Some((drawn * (1.0 + track / em)).round()),
            // Measured: the first is most of half the tracking, the second a quarter of a small glyph's size, and an
            // eighth of a large one's.
            offset: [drawn * track / em * 0.415, (size / 4.0).min((6.0 - size / 8.0).max(size / 8.0))],
        })
    }

    fn of(font: &FontRef<'_>, size: f32) -> Option<Self> {
        if font.expect_table(Tag::new(*b"glyf")).is_ok() {
            return None;
        }
        let bitmaps = font.color_bitmaps().ok()??;
        let index = (0..bitmaps.strike_count()).min_by_key(|&i| {
            bitmaps.strike(i).ok().flatten().map_or(f32::MAX, |s| (f32::from(s.ppem_y()) - size).abs()) as u32
        })?;
        // The table's `BitmapSize` records are 48 bytes and start at 8, their line's ascent and descent at 16.
        let line = font.expect_table(Tag::new(*b"CBLC")).ok()?.get(8 + index as usize * 48 + 16..)?;
        let (ascent, descent) = (f32::from(*line.first()? as i8), -f32::from(*line.get(1)? as i8));
        // FreeType's matrix for it is in 1/64.
        let scale = (size / (ascent + descent) * 64.0).floor().max(1.0) / 64.0;
        let ppem = f32::from(bitmaps.strike(index).ok()??.ppem_y());
        (ascent + descent > 0.0).then_some(Self {
            index,
            scale,
            ascent: ascent * scale,
            descent: descent * scale,
            size: ppem * scale,
            advance: None,
            offset: [0.0; 2],
        })
    }
}

/// A [`FontSpec`] and what it resolved to.
#[derive(Debug)]
pub struct Font {
    pub spec: FontSpec,
    pub hash: u64,
    /// The families it names that exist, in order.
    pub stack: Vec<FamilyId>,
    pub family: String,
    pub attrs: Attributes,
    pub features: Vec<Feature>,
    /// `features` without kerning.
    pub unkerned: Vec<Feature>,
    pub variations: Vec<Variation>,
    /// The instance of the app's own variable font, by blob, that `spec` got.
    instance: Option<(u64, Axes)>,
    /// `None` on a machine without fonts.
    pub face: Option<Rc<Face>>,
    charmap: Option<CharmapIndex>,
    pub words: RefCell<Vec<Words>>,
    /// Advances and metrics in whole pixels.
    pub whole: bool,
    /// Italic by leaning the shapes of a face that has an axis for it.
    pub leant: bool,
    pub metrics: FontMetrics,
}

impl Font {
    /// Which characters its own face has glyphs for.
    fn letters(&self) -> Option<Charmap<'_>> {
        self.face.as_ref().zip(self.charmap).and_then(|(f, c)| c.charmap(f.data.data.data()))
    }

    /// What stands for the text cut away: Qt makes do with full stops before it takes another font's ellipsis.
    pub fn ellipsis(&self) -> &'static str {
        let letters = self.letters();
        let has = |ch| letters.as_ref().is_some_and(|c| has_glyph(c, ch));
        if !has('\u{2026}') && has('.') { "..." } else { "\u{2026}" }
    }
}

pub struct Fonts {
    pub rules: Rules,
    pub state: FontState,
    pub engine: EngineScratch,
    families: Vec<OwnFamily>,
    by_name: FxMap<String, usize>,
    /// Weight and slant by blob and index, for the faces registered here.
    own_faces: FxMap<(u64, u32), (f32, bool)>,
    /// The files of the system's interface font, by blob.
    system: Vec<u64>,
    fonts: Cache<Font>,
    faces: Cache<Face>,
    /// Loaded symbol and emoji families, tried after a font's own.
    tail: Vec<FamilyId>,
    asked: FxMap<char, ()>,
    /// What draws the characters that neither `tail` nor their script's fonts have.
    strays: FxMap<char, FamilyId>,
    fallback: installed::Fallback,
    /// The characters that no font had when they were asked for: the next loaded one may.
    homeless: Vec<char>,
    pub epoch: u64,
    /// Where words are apart, by blob, index, script and features: it takes reading most of a font's rules.
    edges: Vec<(EdgesKey, Option<Rc<Edges>>)>,
}

type EdgesKey = (u64, u32, [u8; 4], Vec<Feature>);

pub fn font_ref(data: &FontData) -> Option<FontRef<'_>> {
    FontRef::from_index(data.data.data(), data.index).ok()
}

fn raw_coords(coords: &[i16]) -> Vec<F2Dot14> {
    coords.iter().map(|&c| F2Dot14::from_raw(c)).collect()
}

impl Fonts {
    pub fn new(rules: Rules) -> Self {
        rune_text_raster::raster::support::install_raster_type_hooks();
        let mut state = FontState::empty();
        state.isolated = true;
        Self {
            rules,
            state,
            engine: EngineScratch::new(),
            families: Vec::new(),
            by_name: FxMap::default(),
            own_faces: FxMap::default(),
            system: Vec::new(),
            fonts: Cache::new(64, |_| 1),
            faces: Cache::new(64, |_| 1),
            tail: Vec::new(),
            asked: FxMap::default(),
            strays: FxMap::default(),
            fallback: installed::Fallback::default(),
            homeless: Vec::new(),
            epoch: 0,
            edges: Vec::new(),
        }
    }

    /// Family names in the order Qt gives them: the typographic one, then the legacy one of a file whose weight or
    /// width isn't among regular, bold and italic.
    pub fn add(&mut self, blob: FontBlob) -> Result<Vec<String>, String> {
        let data = blob.data();
        let mut found = Vec::new();
        for index in 0.. {
            let Ok(font) = FontRef::from_index(data, index) else { break };
            let Ok(names) = font.name() else { continue };
            let legacy = names.get(1).filter(|n| !n.is_empty());
            let typographic = names.get(16).filter(|n| !n.is_empty());
            let mut own: Vec<String> = typographic.into_iter().chain(legacy).collect();
            own.dedup();
            found.push((index, own));
        }
        if found.is_empty() {
            return Err("not a font".into());
        }
        let private = format!("\u{1}dux {}", self.epoch);
        let info = FontInfoOverride { family_name: Some(private), ..Default::default() };
        let added = self.state.fonts.register_fonts(blob, Some(info));
        let mut names = Vec::new();
        for (id, faces) in added {
            for face in faces {
                let italic = face.style() != FontStyle::Normal;
                self.own_faces.insert((face.blob().id(), face.index()), (face.weight().value(), italic));
                let Some((_, own)) = found.iter().find(|(i, _)| *i == face.index()) else { continue };
                if self.rules == Rules::CoreText {
                    self.add_coretext(id, &face, &own[0]);
                    if !names.contains(&own[0]) {
                        names.push(own[0].clone());
                    }
                    continue;
                }
                for name in own {
                    self.family(name).faces.push(OwnFace {
                        id,
                        blob: face.blob().id(),
                        style: String::new(),
                        instance: Vec::new(),
                        weight: face.weight().value(),
                        italic,
                        width: face.width().ratio(),
                        weights: face.has_weight_axis().then(|| face.weight_range()),
                    });
                    if !names.contains(name) {
                        names.push(name.clone());
                    }
                }
            }
        }
        if names.is_empty() {
            return Err("no usable face in the font".into());
        }
        for ch in self.homeless.drain(..) {
            self.asked.remove(&ch);
        }
        self.outdate();
        Ok(names)
    }

    fn family(&mut self, name: &str) -> &mut OwnFamily {
        let at = *self.by_name.entry(name.to_lowercase()).or_insert_with(|| {
            self.families.push(OwnFamily { name: name.into(), faces: Vec::new() });
            self.families.len() - 1
        });
        &mut self.families[at]
    }

    /// Adds a file's face, or each named instance of a variable one. One of a style that is there takes its place.
    fn add_coretext(&mut self, id: FamilyId, face: &FaceInfo, family: &str) {
        let data = FontData::new(face.blob().clone(), face.index());
        let Some(font) = font_ref(&data) else { return };
        let name = |i: u16| font.name().ok().and_then(|n| n.get(i).map(|n| n.to_string()));
        let own = OwnFace {
            id,
            blob: face.blob().id(),
            style: name(17).or_else(|| name(2)).unwrap_or_default(),
            instance: Vec::new(),
            weight: coretext_weight(face.weight().value()),
            italic: face.style() != FontStyle::Normal,
            width: face.width().ratio(),
            weights: None,
        };
        let mut faces = Vec::new();
        if let Ok(Some(fvar)) = font.fvar() {
            for i in fvar.instances() {
                let at: Axes =
                    fvar.axes().map(|a| a.tag).zip((0..).map_while(|a| Some(i.coordinate(a)?.to_f32()))).collect();
                let on = |tag: &[u8; 4]| at.iter().find(|(t, _)| *t == Tag::new(*tag)).map(|a| a.1);
                faces.push(OwnFace {
                    style: name(i.subfamily_name_id).unwrap_or_default(),
                    weight: on(b"wght").map_or(own.weight, coretext_weight),
                    italic: on(b"slnt").is_some_and(|s| s != 0.0) || on(b"ital").is_some_and(|i| i > 0.0) || own.italic,
                    width: on(b"wdth").map_or(own.width, |w| w / 100.0),
                    instance: at,
                    ..own
                });
            }
        }
        if faces.is_empty() {
            faces.push(own);
        }
        let family = self.family(family);
        for f in faces {
            let same =
                |o: &&mut OwnFace| (o.weight, o.italic, o.width, &o.style) == (f.weight, f.italic, f.width, &f.style);
            match family.faces.iter_mut().find(same) {
                Some(old) => *old = f,
                None => family.faces.push(f),
            }
        }
    }

    /// [`spaces::edges`], once for all sizes.
    pub fn edges(&mut self, font: &Font, script: [u8; 4], chars: impl Iterator<Item = char>) -> Option<Rc<Edges>> {
        let data = &font.face.as_ref()?.data;
        let key = (data.data.id(), data.index, script, font.features.clone());
        if let Some((_, e)) = self.edges.iter().find(|(k, _)| *k == key) {
            return e.clone();
        }
        let e = spaces::edges(&font_ref(data)?, script, &font.features, chars).map(Rc::new);
        if self.edges.len() >= 64 {
            self.edges.clear();
        }
        self.edges.push((key, e.clone()));
        e
    }

    /// Lets go of the words of long texts.
    pub fn rest(&self) {
        self.fonts.each(|f| drop(f.words.take()));
    }

    fn outdate(&mut self) {
        self.epoch += 1;
        self.fonts.clear();
    }

    pub fn families(&self) -> Vec<String> {
        let mut out: Vec<String> = self.families.iter().map(|f| f.name.clone()).collect();
        out.extend(rune_text::fonts::system_fonts::installed_families().iter().map(|f| f.name().to_string()));
        out.sort_by_key(|n| n.to_lowercase());
        out.dedup();
        out
    }

    pub fn font(&mut self, spec: &FontSpec) -> Rc<Font> {
        // Points seldom make whole pixels, which Qt draws all the same.
        if spec.pixel_size.fract() != 0.0 {
            return self.font(&FontSpec { pixel_size: whole_pixels(spec.pixel_size), ..spec.clone() });
        }
        let hash = hash_font(spec);
        if let Some(f) = self.fonts.get(hash, |f| f.spec == *spec) {
            return f;
        }
        let f = Rc::new(self.resolve(spec, hash));
        self.fonts.insert(hash, &f);
        f
    }

    /// The face nearest in width, then slant, then weight. The first registered wins a tie.
    fn own_match<'a>(family: &'a OwnFamily, spec: &FontSpec) -> Option<&'a OwnFace> {
        let weight = f32::from(spec.weight);
        let width = f32::from(spec.stretch) / 100.0;
        let distance = |f: &OwnFace| {
            let nominal = (f.weight - weight).abs();
            // A variable face draws any weight in its range, but a file made for that weight goes first.
            let w = match f.weights {
                Some((lo, hi)) if nominal > 0.0 && (lo..=hi).contains(&weight) => 0.5,
                _ => nominal,
            };
            ((f.width - width).abs(), f.italic != spec.italic, w)
        };
        let mut best: Option<(&OwnFace, (f32, bool, f32))> = None;
        for f in &family.faces {
            let d = distance(f);
            if best.as_ref().is_none_or(|(_, b)| d.partial_cmp(b).is_some_and(|o| o.is_lt())) {
                best = Some((f, d));
            }
        }
        best.map(|(f, _)| f)
    }

    fn resolve(&mut self, spec: &FontSpec, hash: u64) -> Font {
        let mut stack = Vec::new();
        let mut family = String::new();
        let mut instance = None;
        for name in &spec.families {
            let own = self.by_name.get(&name.to_lowercase()).map(|&i| &self.families[i]);
            let (id, found) = if let Some(own) = own {
                let face = Self::own_match(own, spec);
                if let Some(f) = face.filter(|_| stack.is_empty()) {
                    instance = Some((f.blob, f.instance.clone()));
                }
                (face.map(|f| f.id), own.name.clone())
            } else if self.rules == Rules::CoreText && name.eq_ignore_ascii_case(SYSTEM.0) {
                (self.system(), SYSTEM.0.into())
            } else {
                #[cfg(target_os = "linux")]
                let preferred = installed::preferences::preferred(name);
                #[cfg(target_os = "linux")]
                let name = preferred.as_deref().unwrap_or(name);
                let mono = name.eq_ignore_ascii_case("monospace").then(installed::monospace).flatten();
                let name = mono.as_deref().unwrap_or(name);
                let quoted = if name.contains(',') { format!("\"{name}\"") } else { name.to_string() };
                self.state.load_installed(("", ""), &quoted);
                let id = self.state.family_aliases.resolve_id(&self.state.fonts, name);
                (id, id.and_then(|i| self.state.fonts.family_name(i)).map(|n| n.to_string()).unwrap_or_default())
            };
            if let Some(id) = id.filter(|id| !stack.contains(id)) {
                stack.push(id);
                if family.is_empty() {
                    family = found;
                }
            }
        }
        if stack.is_empty()
            && let Some(id) = self.system()
        {
            stack.push(id);
            family = SYSTEM.0.into();
        }
        if stack.is_empty()
            && let Some(id) = self.default_id()
        {
            stack.push(id);
            family = installed::default_family().unwrap_or_default().into();
        }
        if stack.is_empty() {
            self.state.load_slot_fallbacks(("", ""));
            self.sync_tail();
            if let Some(&id) = self.tail.first() {
                stack.push(id);
                family = self.state.fonts.family_name(id).map(|n| n.to_string()).unwrap_or_default();
            }
        }
        let attrs = Attributes::new(
            FontWidth::from_ratio(f32::from(spec.stretch.max(1)) / 100.0),
            if spec.italic { FontStyle::Italic } else { FontStyle::Normal },
            FontWeight::new(f32::from(spec.weight)),
        );
        let mut features: Vec<Feature> =
            spec.features.iter().map(|&(t, v)| Feature::new(t, v.min(u16::MAX.into()) as u16)).collect();
        if !spec.kerning && !spec.features.iter().any(|(t, _)| t == b"kern") {
            features.push(Feature::new(*b"kern", 0));
        }
        let variations: Vec<Variation> = spec.axes.iter().map(|&(t, v)| Variation::new(t, v)).collect();
        let whole = spec.hinting == Hinting::Full && self.rules == Rules::FreeType;
        let mut font = Font {
            spec: spec.clone(),
            hash,
            stack,
            family,
            attrs,
            unkerned: features.iter().copied().chain([Feature::new(*b"kern", 0)]).collect(),
            features,
            variations,
            instance,
            face: None,
            charmap: None,
            words: RefCell::default(),
            whole,
            leant: false,
            metrics: FontMetrics::default(),
        };
        if let Some(m) = self.state.fonts.first_matching_face(&font.stack, attrs) {
            let data = FontData::new(m.face.blob().clone(), m.face.index());
            let mut synthesis: Axes = m.synthesis.variation_settings().iter().map(|&(t, v)| (Tag::new(t), v)).collect();
            if spec.italic {
                let upright = self.leaning_axes(&data);
                font.leant = !upright.is_empty();
                synthesis.retain(|(t, _)| upright.iter().all(|(u, _)| u != t));
                let asked = |t: &Tag| spec.axes.iter().any(|&(a, _)| Tag::new(a) == *t);
                let rest = upright.iter().filter(|(t, _)| !asked(t));
                font.variations.extend(rest.map(|&(t, v)| Variation::new(t.to_bytes(), v)));
            }
            let coords = match self.rules {
                Rules::FreeType => {
                    normalized(&data, synthesis.into_iter().chain(spec.axes.iter().map(|&(t, v)| (Tag::new(t), v))))
                }
                Rules::CoreText => self.coretext_coords(&font, &data, spec.pixel_size, false),
            };
            if self.rules == Rules::CoreText
                && let Some(Ok(Some(fvar))) = font_ref(&data).map(|f| f.fvar())
            {
                let at_rest = fvar.axes().map(|a| Variation::new(a.tag.to_bytes(), a.default_value.to_f32()));
                font.variations = at_rest.collect();
            }
            let face = self.face(&font, &data, spec.pixel_size, &coords, font.leant || m.synthesis.skew().is_some());
            font.charmap = Some(m.face.charmap_index());
            font.metrics = metrics(&face);
            font.face = Some(face);
        }
        // Letters that a font of icons lacks would come from any loaded one: shaping asks for none.
        let lacks_letters = font.letters().is_some_and(|c| ['A', 'a', '0'].iter().any(|&l| !has_glyph(&c, l)));
        if lacks_letters
            && let Some(id) = self.system().or_else(|| self.default_id()).filter(|id| !font.stack.contains(id))
        {
            font.stack.push(id);
        }
        font
    }

    /// The family that is installed for no name.
    fn default_id(&mut self) -> Option<FamilyId> {
        let name = installed::default_family()?;
        self.state.load_installed(("", ""), &format!("\"{name}\""));
        self.state.family_aliases.resolve_id(&self.state.fonts, name)
    }

    /// The axes that would lean an upright face, at rest. Qt doesn't move them for italics but leans the upright shapes
    /// itself, unless the font has a named instance that leans. Except on macOS it doesn't look for one in a font of the
    /// app.
    pub fn leaning_axes(&self, data: &FontData) -> Axes {
        let Some(font) = font_ref(data) else { return Axes::default() };
        let Ok(Some(fvar)) = font.fvar() else { return Axes::default() };
        let axes =
            || fvar.axes().enumerate().filter(|(_, a)| [Tag::new(*b"slnt"), Tag::new(*b"ital")].contains(&a.tag));
        let is_own = self.rules == Rules::FreeType && self.own_faces.contains_key(&(data.data.id(), data.index));
        let leans = |n| fvar.instances().any(|i| i.coordinate(n).is_some_and(|c| c.to_f32() != 0.0));
        if axes().any(|(n, a)| a.default_value.to_f32() != 0.0 || !is_own && leans(n as u16)) {
            return Axes::default();
        }
        axes().map(|(_, a)| (a.tag, 0.0)).collect()
    }

    /// The coordinates a run of `font` is measured and drawn at, when it was shaped with `data` at `shaped`.
    pub fn coords(&self, font: &Font, data: &FontData, size: f32, shaped: &[i16]) -> Vec<i16> {
        match self.rules {
            Rules::FreeType => shaped.to_vec(),
            Rules::CoreText => self.coretext_coords(font, data, size, false),
        }
    }

    /// The instance `font` has of the face `data`: named or of its weight, if this is the font itself or the
    /// system's. Other fonts stand in as they are, and the Chinese one, which is at rest elsewhere, as regular.
    fn instance(&self, font: &Font, data: &FontData) -> Option<Axes> {
        let (blob, weight) = (data.data.id(), font.spec.weight);
        if self.system.contains(&blob) {
            let step = system_step(weight);
            return Some(vec![(WGHT, SYSTEM_WEIGHTS[step])]);
        }
        match &font.instance {
            Some((own, at)) => (*own == blob).then(|| at.clone()),
            None if font.face.as_ref().is_none_or(|f| f.data.data.id() == blob) => {
                Some(vec![(WGHT, f32::from(weight))])
            }
            None if chinese(data) => Some(vec![(WGHT, 400.0)]),
            None => None,
        }
    }

    /// The named instance, the optical size, then what the app asks for. Shapes that Qt scales itself lose an optical
    /// size that is the font's default; others lose it when no other value counts.
    fn coretext_coords(&self, font: &Font, data: &FontData, size: f32, scaled: bool) -> Vec<i16> {
        let Some(Ok(Some(fvar))) = font_ref(data).map(|f| f.fvar()) else { return Vec::new() };
        let mut axes = self.instance(font, data).unwrap_or_default();
        axes.push((OPSZ, size));
        let own = || font.spec.axes.iter().map(|&(t, v)| (Tag::new(t), v));
        let moves = |(t, v)| fvar.axes().find(|a| a.tag == t).is_some_and(|a| a.default_value.to_f32() != v);
        let optical = if scaled { own().any(|(t, v)| t == OPSZ && moves((t, v))) } else { own().any(moves) };
        axes.extend(own().filter(|&(t, _)| t != OPSZ || optical));
        normalized(data, axes.into_iter())
    }

    /// The system's interface font, on macOS.
    fn system(&mut self) -> Option<FamilyId> {
        if self.rules != Rules::CoreText {
            return None;
        }
        self.state.load_installed(("", ""), SYSTEM.1);
        let id = self.state.family_aliases.resolve_id(&self.state.fonts, SYSTEM.1)?;
        if self.system.is_empty() {
            let upright = Attributes::default();
            for a in [upright, Attributes { style: FontStyle::Italic, ..upright }] {
                self.system.extend(self.state.fonts.first_matching_face(&[id], a).map(|m| m.face.blob().id()));
            }
        }
        Some(id)
    }

    /// The face a run was shaped with, for `font`.
    pub fn face(&mut self, font: &Font, data: &FontData, size: f32, coords: &[i16], skew: bool) -> Rc<Face> {
        let variable = font_ref(data)
            .is_some_and(|f| matches!(f.fvar(), Ok(Some(v)) if v.axes().any(|a| a.tag == WGHT)))
            && (self.rules == Rules::FreeType || self.instance(font, data).is_some());
        let bold = font.spec.weight >= BOLD && !variable && self.weight_of(data) < BOLD_FACE;
        let coords_key = key_of(coords);
        // Qt takes the shapes it scales itself from the font at the size of its em, and so with that optical size.
        let em = font_ref(data).and_then(|f| f.head().ok()).map_or(1000.0, |h| f32::from(h.units_per_em));
        let scaled = (self.rules == Rules::CoreText)
            .then(|| self.coretext_coords(font, data, em, true))
            .filter(|c| c != coords)
            .map(|c| {
                let key = key_of(&c);
                (c, key)
            });
        let (id, index) = (data.data.id(), data.index);
        let typographic = font.spec.typographic_line;
        let hash = hash_of((id, index, size.to_bits(), coords_key, skew, bold, font.whole, typographic));
        let same = |f: &Face| {
            f.data.data.id() == id
                && f.data.index == index
                && f.size == size
                && f.coords == coords
                && f.oblique == skew
                && f.bold == bold
                && f.scaled == scaled
        };
        if let Some(f) = self.faces.get(hash, same) {
            return f;
        }
        let mut face = Face {
            data: data.clone(),
            size,
            coords: coords.to_vec(),
            coords_key,
            scaled,
            oblique: skew,
            bold,
            ascent: 0,
            descent: 0,
            leading: 0,
            units_per_em: 1000.0,
            rules: self.rules,
            outlines: false,
            tracking: Tracking::default(),
            strike: None,
            advances: RefCell::default(),
            overhangs: RefCell::default(),
            exact: RefCell::default(),
            boxes: RefCell::default(),
        };
        if let Some(f) = font_ref(data) {
            let mut m = f.scaled_metrics(Some(size), &raw_coords(coords));
            match self.rules {
                Rules::FreeType => line_of(&f, size, typographic, &mut m),
                Rules::CoreText => apple_line_of(&f, size, &mut m),
            }
            if font.whole {
                let px = |v: f32| v.round() as i32 * UNIT as i32;
                (face.ascent, face.descent) = (px(m.ascent), px(-m.descent));
                face.leading = px(m.ascent - m.descent + m.leading) - face.ascent - face.descent;
            } else {
                (face.ascent, face.descent, face.leading) = (fixed(m.ascent), fixed(-m.descent), fixed(m.leading));
            }
            face.units_per_em = f32::from(m.units_per_em.max(1));
            if self.rules == Rules::CoreText && chinese(data) {
                (face.ascent, face.descent) = SYSTEM_LINE.map(|v| fixed(v * size)).into();
            }
            let shapes = [*b"glyf", *b"CFF ", *b"CFF2"];
            face.strike = match self.rules {
                Rules::FreeType => Strike::of(&f, size),
                Rules::CoreText => Strike::apple(data, size),
            };
            face.outlines = face.strike.is_none() && shapes.iter().any(|t| f.table_record(Tag::new(*t)).is_some());
            if self.rules == Rules::CoreText
                && let Some(t) = f.table_data(TRAK).and_then(|t| Trak::parse(t).ok())
            {
                let (between, k) = (t.horizontal_tracking(size), size / face.units_per_em);
                let units = between.trunc();
                face.tracking =
                    Tracking { advance: units * k, again: face.shaper_units(units), shaped: between.round() };
            }
            if let Some(s) = &face.strike {
                (face.ascent, face.descent, face.leading) = (fixed(s.ascent), fixed(s.descent), 0);
            }
        }
        let face = Rc::new(face);
        self.faces.insert(hash, &face);
        face
    }

    /// What the file calls the style it has.
    pub fn style_name(font: &Font) -> String {
        let names = font.face.as_ref().and_then(|face| font_ref(&face.data)?.name().ok());
        names.and_then(|n| Some(n.get(17).or_else(|| n.get(2))?.to_string())).unwrap_or_default()
    }

    /// What Qt says it found for `font`, under CoreText's rules.
    pub fn info(&self, font: &Font) -> FontInfo {
        let spec = &font.spec;
        let Some(face) = &font.face else { return FontInfo::default() };
        let own = self.by_name.get(&font.family.to_lowercase()).and_then(|&i| Self::own_match(&self.families[i], spec));
        let (mut weight, italic, style) = match own {
            Some(f) => (f.weight as u16, f.italic, f.style.clone()),
            None if self.system.contains(&face.data.data.id()) => {
                let step = system_step(spec.weight);
                let style = SYSTEM_STYLES[step].to_owned() + if spec.italic { " Italic" } else { "" };
                ((step as u16 + 1) * 100, spec.italic, style)
            }
            None => (self.weight_of(&face.data) as u16, spec.italic && !face.oblique, Self::style_name(font)),
        };
        if face.bold {
            weight = spec.weight;
        }
        FontInfo { family: font.family.clone(), style, weight, bold: weight > 400, italic }
    }

    fn weight_of(&self, data: &FontData) -> f32 {
        if let Some((w, _)) = self.own_faces.get(&(data.data.id(), data.index)) {
            return *w;
        }
        font_ref(data).map_or(400.0, |f| f.os2().map_or(400.0, |t| f32::from(t.weight_class)))
    }

    /// Loads the installed fonts for what `font` lacks in `text`, before it is shaped: shaping would settle for any
    /// loaded font that has a glyph.
    pub fn load_fallbacks(&mut self, text: &str, font: &Font) -> bool {
        if text.is_ascii() {
            return false;
        }
        let charmap = font.letters();
        let mut routes = Vec::new();
        fallback::routes_into(text, &mut routes);
        let mut missing = String::new();
        let mut needed = false;
        for (i, ch) in text.char_indices() {
            if ch.is_ascii() {
                continue;
            }
            let emoji = routes.iter().any(|(r, k)| r.contains(&i) && matches!(k, fallback::Route::Emoji));
            let covered = !emoji && charmap.as_ref().is_some_and(|c| has_glyph(c, ch));
            needed |= !covered;
            if !covered && self.asked.insert(ch, ()).is_none() {
                missing.push(ch);
            }
        }
        if missing.is_empty() {
            return needed;
        }
        let style = TextStyle::new(font.spec.pixel_size, f32::from(font.spec.weight));
        fallback::routes_into(&missing, &mut routes);
        self.state.load_fallbacks(
            ("", ""),
            &missing,
            style,
            &[],
            &rune_text_types::span::map::SpanMap::empty(),
            &[],
            &routes,
            None,
        );
        self.sync_tail();
        self.find_strays(&missing, &routes, font);
        needed
    }

    /// Rune finds the installed fonts of all but private characters, and looks at no loaded one.
    fn find_strays(&mut self, missing: &str, routes: &[(Range<usize>, fallback::Route)], font: &Font) {
        let mut tail = FamilyCoverage::from_ids(self.tail.clone(), font.attrs);
        let mut lost = Vec::new();
        for (i, ch) in missing.char_indices() {
            let is_private = self.rules == Rules::FreeType && rune_unicode::script(ch) == rune_unicode::Script::Unknown;
            if needs_no_font(ch) && !is_private
                || routes.iter().any(|(r, _)| r.contains(&i))
                || tail.covers(&self.state.fonts, ch)
            {
                continue;
            }
            let script = rune_unicode::script(ch);
            if script == rune_unicode::Script::Inherited {
                continue;
            }
            let tag = if is_cjk_common_char(ch, script) { *b"Hani" } else { script.iso15924_tag() };
            let of_script = self.state.fonts.fallback_families(FallbackKey::new(Script::from_bytes(tag), None));
            if !FamilyCoverage::from_ids(of_script, font.attrs).covers(&self.state.fonts, ch) {
                lost.push(ch);
            }
        }
        let (private, other): (Vec<char>, Vec<char>) = lost.into_iter().partition(|ch| needs_no_font(*ch));
        let fonts = if private.is_empty() { Vec::new() } else { self.fallback.fonts_of(&font.family, &private) };
        for (ch, found) in private.into_iter().zip(fonts).chain(other.into_iter().map(|ch| (ch, None))) {
            let installed = found.and_then(|(blob, index)| {
                let families = self.state.fonts.register_fonts(blob, None);
                let of_index = families.iter().find(|(_, faces)| faces.iter().any(|f| f.index() == index));
                of_index.or(families.first()).map(|(id, _)| *id)
            });
            if installed.is_none() {
                self.homeless.push(ch);
            }
            if let Some(id) = self.first_with(ch, installed) {
                self.strays.insert(ch, id);
            }
        }
    }

    /// The installed font or a loaded one, in the order of fontconfig: those with all letters of English come first.
    fn first_with(&self, ch: char, installed: Option<FamilyId>) -> Option<FamilyId> {
        const FOREIGN: &str = "ÀÇÈÉÊËÏÑÔÖàçèéêëïñôö";
        let loaded = self.families.iter().flat_map(|f| f.faces.iter().map(|f| f.id));
        let mut other = None;
        for id in installed.into_iter().chain(loaded) {
            let Some(m) = self.state.fonts.first_matching_face(&[id], Attributes::default()) else { continue };
            let Some(map) = m.face.charmap_index().charmap(m.face.blob().data()) else { continue };
            let has = |c: char| has_glyph(&map, c);
            if !has(ch) {
                continue;
            }
            if ('A'..='Z').chain('a'..='z').chain(FOREIGN.chars()).all(has) {
                return Some(id);
            }
            other.get_or_insert(id);
        }
        other
    }

    /// The characters of `text` that a font apart draws, as `font` lacks them.
    pub fn strays(&self, text: &str, font: &Font) -> Vec<(Range<usize>, FamilyId)> {
        if self.strays.is_empty() || text.is_ascii() {
            return Vec::new();
        }
        let charmap = font.letters();
        let mut out: Vec<(Range<usize>, FamilyId)> = Vec::new();
        for (i, ch) in text.char_indices().filter(|(_, ch)| !ch.is_ascii()) {
            let Some(&id) = self.strays.get(&ch) else { continue };
            if charmap.as_ref().is_some_and(|c| has_glyph(c, ch)) {
                continue;
            }
            let end = i + ch.len_utf8();
            match out.last_mut() {
                Some((r, last)) if r.end == i && *last == id => r.end = end,
                _ => out.push((i..end, id)),
            }
        }
        out
    }

    #[cfg(target_os = "linux")]
    pub fn script_family(&self, font: &Font, ch: char, script: rune_unicode::Script) -> Option<(FamilyId, bool)> {
        use rune_unicode::Script::*;
        // Direction arrows have ambiguous East Asian width. With a CJK locale
        // Qt selects the regional fallback before the generic symbol face.
        let arrow = matches!(ch, '←'..='↓') && installed::preferences::cjk_language();
        let regional = arrow || matches!(script, Han | Hangul | Hiragana | Katakana | Bopomofo);
        let semitic = matches!(script, Arabic | Hebrew);
        if !regional
            && !semitic
            && !matches!(
                script,
                Devanagari | Bengali | Gujarati | Gurmukhi | Kannada | Malayalam | Tamil | Telugu | Oriya | Sinhala
            )
        {
            return None;
        }
        let fonts = &self.state.fonts;
        let covers_char = |id: &FamilyId, ch| {
            fonts.first_matching_face(&[*id], font.attrs).is_some_and(|m| {
                m.face.charmap_index().charmap(m.face.blob().data()).is_some_and(|c| has_glyph(&c, ch))
            })
        };
        let covers = |id: &FamilyId| covers_char(id, ch);
        if font.stack.iter().any(covers) {
            return None;
        }
        if regional || semitic {
            // Some fixed-cell fonts (including Fira Code Nerd Font) clear post.isFixedPitch
            // because they include double-width icons. Compare ordinary Latin advances.
            let mono = font.face.as_ref().is_some_and(|f| {
                let width = |c| f.glyph_of(c).map(|g| f.set_width(g));
                width('i').is_some_and(|w| w > 0 && width('W') == Some(w) && width('0') == Some(w))
            });
            if semitic && !mono {
                return None;
            }
            installed::preferences::families(mono)
                .iter()
                .filter_map(|n| fonts.family_id(n))
                .find(|id| covers(id) && (!arrow || covers_char(id, '一')))
                .map(|id| (id, false))
        } else {
            fonts
                .family_ids()
                .into_iter()
                .filter(|id| fonts.family_name(*id).is_some_and(|n| !n.starts_with('\u{1}')))
                .find(covers)
                .map(|id| (id, true))
        }
    }

    // A matching style name wins over distance in weight. A variable primary
    // can still be named Regular at 700. Qt then emboldens the fallback.
    #[cfg(target_os = "linux")]
    pub fn matches_regular_style(&self, font: &Font, id: FamilyId) -> bool {
        if font.instance.is_none() || Self::style_name(font) != "Regular" {
            return false;
        }
        let mut attrs = font.attrs;
        attrs.weight = FontWeight::new(400.);
        self.state.fonts.first_matching_face(&[id], attrs).is_some_and(|m| {
            let data = FontData::new(m.face.blob().clone(), m.face.index());
            font_ref(&data)
                .and_then(|f| f.name().ok())
                .is_some_and(|n| n.get(17).or_else(|| n.get(2)).as_deref() == Some("Regular"))
        })
    }

    #[cfg(target_os = "linux")]
    pub fn emoji_follower(&mut self) -> Option<FamilyId> {
        let name = installed::monospace()?;
        if let Some(id) = self.state.fonts.family_id(&name) {
            return Some(id);
        }
        self.state.load_installed(("", ""), &format!("\"{name}\""));
        self.state.family_aliases.resolve_id(&self.state.fonts, &name)
    }

    /// The emoji of `text` and what draws them: the colour font, before others that have some of them in black.
    pub fn emoji(&self, text: &str) -> Option<(FamilyId, Vec<Range<usize>>)> {
        if text.is_ascii() {
            return None;
        }
        let id = self.state.family_aliases.resolve_id(&self.state.fonts, self.state.emoji?)?;
        let mut routes = Vec::new();
        fallback::routes_into(text, &mut routes);
        let ranges: Vec<_> =
            routes.into_iter().filter(|(_, k)| matches!(k, fallback::Route::Emoji)).map(|(r, _)| r).collect();
        (!ranges.is_empty()).then_some((id, ranges))
    }

    /// `font`'s stack with the script family `id` first.
    pub fn preferred_stack(&self, id: FamilyId, font: &Font) -> FamilyStack {
        let mut stack = FamilyStack::from_slice(&[id]);
        for &other in self.stack(font).iter().filter(|&&o| o != id) {
            stack.push(other);
        }
        stack.set_explicit_len(1);
        stack
    }

    fn sync_tail(&mut self) {
        let (state, tail) = (&self.state, &mut self.tail);
        tail.clear();
        let names = state.emoji.iter().chain(&state.symbol_families).chain(state.math.iter().flatten());
        for name in names {
            if let Some(id) = state.family_aliases.resolve_id(&state.fonts, name)
                && !tail.contains(&id)
            {
                tail.push(id);
            }
        }
        // The emoji family has digits and signs too: anywhere but first, it only gets what others lack.
        if tail.len() > 1 && state.emoji.is_some() {
            tail.rotate_left(1);
        }
    }

    pub fn stack(&self, font: &Font) -> FamilyStack {
        let mut stack = FamilyStack::from_slice(&font.stack);
        let explicit = font.stack.len();
        for &id in self.tail.iter().filter(|id| !font.stack.contains(id)) {
            stack.push(id);
        }
        stack.set_explicit_len(explicit);
        stack
    }
}

/// Glyph 0 stands for a missing one.
fn has_glyph(map: &Charmap<'_>, ch: char) -> bool {
    map.map(ch).is_some_and(|g| g != 0)
}

fn chinese(data: &FontData) -> bool {
    font_ref(data).and_then(|f| f.name().ok()).and_then(|n| n.get(1)).is_some_and(|n| n.contains(CHINESE))
}

fn key_of(coords: &[i16]) -> u64 {
    coords.iter().fold(0u64, |h, &c| h.wrapping_mul(31).wrapping_add(u64::from(c as u16)))
}

/// Normalized coordinates of `axes`, of which the last wins, and none for a face at its defaults, as the shaper has it.
fn normalized(data: &FontData, axes: impl Iterator<Item = (Tag, f32)>) -> Vec<i16> {
    let (axes, mut coords) = (axes.collect::<Axes>(), Vec::new());
    if font_ref(data).is_none_or(|f| f.normalize_coords(&axes, &mut coords).is_err()) {
        coords.clear();
    }
    if coords.iter().all(|c| c.to_raw() == 0) {
        coords.clear();
    }
    coords.iter().map(|c| c.to_raw()).collect()
}

/// Qt takes a line's height from the OS/2 table, if that has one: the typographic one where the font says so, else the
/// one for Windows, which has no space between lines. An app can ask for the typographic one.
fn line_of(font: &FontRef, size: f32, typographic_line: bool, m: &mut ScaledMetrics) {
    const USE_TYPOGRAPHIC: u16 = 1 << 7;
    let (Ok(os2), Ok(hhea)) = (font.os2(), font.hhea()) else { return };
    let typographic = [os2.s_typo_ascender, os2.s_typo_descender, os2.s_typo_line_gap].map(i32::from);
    let windows = [i32::from(os2.us_win_ascent), -i32::from(os2.us_win_descent), 0];
    let own = [hhea.ascender, hhea.descender, hhea.line_gap].map(i32::from);
    let is_there = |v: [i32; 3]| v[0] != 0 || v[1] != 0;
    let typographic_line = typographic_line || os2.fs_selection & USE_TYPOGRAPHIC != 0;
    let line = if typographic_line && is_there(typographic) {
        typographic
    } else if !typographic_line && is_there(windows) {
        windows
    } else if is_there(own) {
        own
    } else if is_there(typographic) {
        typographic
    } else {
        [0; 3]
    };
    let line = line.map(|v| v as f32 * size / f32::from(m.units_per_em.max(1)));
    // Those already there can be the same, and vary with a variable font.
    let plain = font.scaled_metrics(Some(size), &[]);
    if [plain.ascent, plain.descent, plain.leading].iter().zip(line).any(|(a, b)| (a - b).abs() > 1e-3) {
        [m.ascent, m.descent, m.leading] = line;
    }
}

/// CoreText reads `hhea`, and the typographic line of `OS/2` only where that is empty. It keeps them by the em, in 16.16.
fn apple_line_of(font: &FontRef, size: f32, m: &mut ScaledMetrics) {
    let Ok(hhea) = font.hhea() else { return };
    let mut line = [hhea.ascender, hhea.descender, hhea.line_gap];
    if line[..2] == [0; 2]
        && let Ok(os2) = font.os2()
    {
        line = [os2.s_typo_ascender, os2.s_typo_descender, os2.s_typo_line_gap];
    }
    let em = f32::from(m.units_per_em.max(1));
    let [ascent, descent, leading] = line.map(|v| (f32::from(v) / em * 65536.0).round() / 65536.0 * size);
    // A variable font's change it.
    let plain = font.scaled_metrics(Some(size), &[]);
    m.ascent = ascent + (m.ascent - plain.ascent);
    m.descent = descent + (m.descent - plain.descent);
    m.leading = leading + (m.leading - plain.leading);
}

fn metrics(face: &Face) -> FontMetrics {
    let Some(font) = font_ref(&face.data) else { return FontMetrics::default() };
    let m = font.scaled_metrics(Some(face.size), &raw_coords(&face.coords));
    let (ascent, descent, leading) = (px(face.ascent), px(face.descent), px(face.leading));
    let snap = |v: f32| px(to_units(v.into()));
    let scale = f64::from(face.size / face.units_per_em);
    let hhea = font.hhea().ok();
    if face.rules == Rules::CoreText {
        let cut = |v: f32| px(fixed(v));
        let under = m.underline.unwrap_or_default();
        let x_height = cut(m.x_height.unwrap_or(m.ascent / 2.0));
        return FontMetrics {
            ascent,
            descent,
            leading,
            height: ascent + descent,
            line_spacing: ascent + descent + leading,
            x_height,
            cap_height: cut(m.cap_height.unwrap_or(m.ascent)),
            average_char_width: m.average_width.map_or(x_height, cut),
            // Qt takes no glyph to be wider than this one.
            max_char_width: face.glyph_of('W').map_or(0.0, |g| px(face.advance_units(g))),
            min_left_bearing: hhea.as_ref().map_or(0.0, |h| f64::from(h.min_left_side_bearing) * scale),
            min_right_bearing: hhea.as_ref().map_or(0.0, |h| f64::from(h.min_right_side_bearing) * scale),
            underline_position: cut(-under.offset),
            overline_position: ascent + 1.0,
            strikeout_position: ascent / 3.0,
            line_width: cut(under.thickness),
        };
    }
    let x_height = snap(m.x_height.unwrap_or(m.ascent / 2.0));
    let (under, thick) = m.underline.map_or((face.size / 10.0, face.size / 20.0), |u| (-u.offset, u.thickness));
    // FreeType gives the line's middle, from which Qt takes half the thickness again.
    let under = to_units((under + thick / 2.0).into()) - to_units(thick.into()) / 2;
    FontMetrics {
        ascent,
        descent,
        leading,
        height: ascent + descent,
        line_spacing: ascent + descent + leading,
        x_height,
        cap_height: snap(m.cap_height.unwrap_or(m.ascent)),
        average_char_width: m.average_width.map_or(x_height, snap),
        max_char_width: m.max_width.map_or(0.0, |w| px(to_units(w.into())).round()),
        min_left_bearing: hhea.as_ref().map_or(0.0, |h| f64::from(h.min_left_side_bearing) * scale),
        min_right_bearing: hhea.as_ref().map_or(0.0, |h| f64::from(h.min_right_side_bearing) * scale),
        underline_position: px(under),
        overline_position: ascent + 1.0,
        strikeout_position: ascent / 3.0,
        line_width: snap(thick).max(1.0),
    }
}

#[derive(Default)]
struct Bounds(Option<[f32; 4]>);

impl Bounds {
    fn add(&mut self, x: f32, y: f32) {
        let b = self.0.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
}

/// Control points too: FreeType's box, which Qt reads, is that of the control points.
impl OutlineSink for Bounds {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.add(cx, cy);
        self.add(x, y);
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        self.add(ax, ay);
        self.add(bx, by);
        self.add(x, y);
    }
    fn close(&mut self) {}
}

impl Face {
    /// The coordinates `render` draws at, and their key.
    pub fn shapes(&self, render: TextRender) -> (&[i16], u64) {
        match &self.scaled {
            Some((coords, key)) if render != TextRender::Native => (coords, *key),
            _ => (&self.coords, self.coords_key),
        }
    }

    /// Draws `glyph` at `coords` into `sink` in font units, y up, upright.
    pub fn outline(&self, glyph: u32, coords: &[i16], sink: &mut impl OutlineSink) {
        let mut scratch = GlyphScratch::new();
        if let Some(f) = font_ref(&self.data) {
            // A glyph without an outline (a bitmap, a space) leaves the sink empty, which is what it draws.
            _ = f.outline_glyph(GlyphId::new(glyph as u16), &raw_coords(coords), &mut scratch, sink);
        }
    }

    /// Ascent, descent and leading.
    pub fn height(&self) -> [i32; 3] {
        [self.ascent, self.descent, self.leading]
    }

    pub fn has_outlines(&self) -> bool {
        self.outlines
    }

    /// Whether `render` draws the bold that the font lacks. What Qt scales itself on macOS gets wider for it alone.
    pub fn thickened(&self, render: TextRender) -> bool {
        self.bold && (self.rules == Rules::FreeType || render == TextRender::Native)
    }

    pub fn is_bitmap(&self) -> bool {
        self.strike.is_some()
    }

    /// The size to have Rune draw it at.
    pub fn drawn_size(&self) -> f32 {
        self.strike.as_ref().map_or(self.size, |s| s.size)
    }

    /// From the pen to the left bottom of a glyph that is a bitmap, where Rune doesn't place it as Qt does.
    pub fn bitmap_offset(&self) -> Option<[f32; 2]> {
        self.strike.as_ref().filter(|_| self.rules == Rules::CoreText).map(|s| s.offset)
    }

    /// The advance of a glyph that is a bitmap, in pixels.
    pub fn bitmap_advance(&self, glyph: u32) -> Option<f32> {
        let strike = self.strike.as_ref()?;
        if let Some(advance) = strike.advance {
            return Some(if self.advance(glyph) == 0.0 { 0.0 } else { advance });
        }
        let bitmaps = font_ref(&self.data)?.color_bitmaps().ok()??;
        let g = bitmaps.strike(strike.index).ok()??.glyph(GlyphId::new(glyph as u16)).ok()??;
        Some(f32::from(g.metrics.advance) * strike.scale)
    }

    pub fn rules(&self) -> Rules {
        self.rules
    }

    pub fn slant(&self) -> f32 {
        f32::from(self.lean()).to_radians().tan()
    }

    /// The slant in degrees.
    pub fn lean(&self) -> u8 {
        if self.oblique { self.rules.lean() } else { 0 }
    }

    /// Left, top, right and bottom of the glyph around its origin, in pixels, y down.
    pub fn bounds(&self, glyph: u32) -> Option<[f32; 4]> {
        *self.boxes.borrow_mut().entry(glyph).or_insert_with(|| self.leaning(glyph, self.slant()))
    }

    fn leaning(&self, glyph: u32, slant: f32) -> Option<[f32; 4]> {
        let mut b = Bounds::default();
        self.outline(glyph, &self.coords, &mut b);
        let k = self.size / self.units_per_em;
        b.0.map(|[x0, y0, x1, y1]| [(x0 + y0 * slant) * k, -y1 * k, (x1 + y1 * slant) * k, -y0 * k])
    }

    /// How far the glyph's ink passes its advance, in [`UNIT`]s. Qt takes both from whole pixels and widens a line by
    /// it, so that italics aren't cut off at the end.
    pub fn overhang(&self, glyph: u32) -> i32 {
        *self.overhangs.borrow_mut().entry(glyph).or_insert_with(|| {
            if self.rules == Rules::CoreText {
                return (-self.bearings(glyph).1).max(0);
            }
            let whole = |v: f32| (v * 64.0).round() / 64.0;
            let right = if self.oblique {
                // Qt draws at 12 degrees but measures the upright box leaning by three eighths
                // after FreeType fits its height to whole pixels.
                self.leaning(glyph, 0.0)
                    .map_or(0.0, |b| (whole(b[2]).ceil() + (-b[1] * self.fitting()).round() * 0.375).ceil())
            } else {
                self.bounds(glyph).map_or(0.0, |b| whole(b[2]).ceil())
            };
            let advance = whole(self.advance(glyph)).round();
            // FreeType, which Qt measures with, adds this to a bold glyph's box and to its advance, there with halves
            // rounded down.
            let bold = if self.bold { whole(self.size / 24.0) } else { 0.0 };
            let (right, advance) = (right + bold.ceil(), advance + (bold - 0.5).ceil());
            ((right - advance).max(0.0) * 64.0) as i32
        })
    }

    /// What FreeType's hinter scales heights by, so that small letters are whole pixels high. It rather makes them
    /// higher.
    fn fitting(&self) -> f32 {
        let small = self.glyph_of('o').and_then(|g| self.leaning(g, 0.0)).map_or(0.0, |b| (-b[1] * 64.0).round());
        let fitted = ((small + 40.0) / 64.0).floor() * 64.0;
        if small > 0.0 && fitted > 0.0 { fitted / small } else { 1.0 }
    }

    /// Of the glyph alone, in pixels.
    pub fn advance(&self, glyph: u32) -> f32 {
        *self.advances.borrow_mut().entry(glyph).or_insert_with(|| {
            let (gid, coords) = (GlyphId::new(glyph as u16), raw_coords(&self.coords));
            let Some(f) = font_ref(&self.data) else { return 0.0 };
            // FreeType rounds the scale, and what a variable font adds to whole font units. CoreText doesn't.
            if self.rules == Rules::CoreText
                && let Ok(hvar) = f.hvar()
                && (coords.is_empty() || hvar.is_some())
                && let Some(base) = f.hmtx().ok().and_then(|h| h.advance(gid))
            {
                let added = hvar.filter(|_| !coords.is_empty()).map_or(0.0, |v| v.advance_delta(gid, &coords));
                return (f32::from(base) + added) * self.size / self.units_per_em;
            }
            f.advance_width(gid, Some(self.size), &coords).unwrap_or(0.0)
        })
    }

    /// What is left free on each side of a glyph's ink, under CoreText's rules, in [`UNIT`]s.
    pub fn bearings(&self, glyph: u32) -> (i32, i32) {
        let [left, _, ink, _] = self.coretext_box(glyph);
        (left, self.advance_units(glyph) - left - ink)
    }

    /// Left, top, width and height of the ink as CoreText gives them to Qt, in [`UNIT`]s. All 0 without any.
    pub fn coretext_box(&self, glyph: u32) -> [i32; 4] {
        // CoreText widens the box of a leaning glyph by what its whole height leans, from the same left.
        let upright = if self.oblique { self.leaning(glyph, 0.0) } else { self.bounds(glyph) };
        upright.map_or([0; 4], |[x0, y0, x1, y1]| [x0, y0, x1 - x0 + (y1 - y0) * self.slant(), y1 - y0].map(fixed))
    }

    /// The advance CoreText gives Qt, in [`UNIT`]s.
    fn advance_units(&self, glyph: u32) -> i32 {
        match self.advance(glyph) {
            0.0 => 0,
            a => fixed(a + self.tracking.advance),
        }
    }

    /// How wide a glyph is set that nothing kerns, in [`UNIT`]s.
    pub fn set_width(&self, glyph: u32) -> i32 {
        self.advance_units(glyph) + self.tracking.again
    }

    /// The advance of a glyph under CoreText's rules, in [`UNIT`]s, that the shaper made `shaped` pixels wide with
    /// `base`, its own instance of this face. What it added there, the kerning, stays as it is.
    pub fn respaced(&self, base: &Self, glyph: u32, shaped: f32) -> i32 {
        let own = base.advance(glyph);
        if shaped == 0.0 && own != 0.0 {
            // A character that isn't shown.
            return 0;
        }
        // Marks aren't tracked.
        let t = if own == 0.0 { Tracking::default() } else { self.tracking };
        let kerning = (shaped - own) / self.size * self.units_per_em - t.shaped;
        self.advance_units(glyph) + self.shaper_units(kerning.round()) + t.again
    }

    /// Whole font units in [`UNIT`]s as Qt's shaper scales them, halves up.
    fn shaper_units(&self, units: f32) -> i32 {
        (f64::from(units) * f64::from(self.size) * UNIT / f64::from(self.units_per_em) + 0.5).floor() as i32
    }

    /// Pixels that the shaper added to an advance, in [`UNIT`]s. They are whole font units, of which many scale to a half.
    pub fn kerning(&self, pixels: f32) -> i32 {
        self.shaper_units((pixels * self.units_per_em / self.size).round())
    }

    /// The advance in pixels, and in [`UNIT`]s as FreeType scales it: in 16.16 with a rounded scale, then cut off.
    pub fn exact_advance(&self, glyph: u32) -> (f32, i32) {
        *self.exact.borrow_mut().entry(glyph).or_insert_with(|| {
            let v = self.advance(glyph);
            let (size, em) = (f64::from(self.size), f64::from(self.units_per_em));
            let units = (f64::from(v) * em / size).round();
            let scale = (size * UNIT * 65536.0 / em).round();
            (v, ((units * scale / UNIT).round() / 1024.0).floor() as i32)
        })
    }

    pub fn glyph_of(&self, c: char) -> Option<u32> {
        let glyph = font_ref(&self.data)?.cmap().ok()?.map(c)?;
        Some(glyph.to_u16().into())
    }
}

#[cfg(feature = "native")]
impl Fonts {
    /// In the order that has Rune, which takes the first of equals, agree with [`Self::own_match`].
    pub(super) fn app_blobs(&self) -> impl Iterator<Item = FontBlob> {
        let mut ids: Vec<_> = self.own_faces.keys().map(|&(id, _)| id).filter(|&id| self.has_style(id)).collect();
        ids.sort_unstable();
        ids.dedup();
        if self.rules == Rules::CoreText {
            ids.reverse();
        }
        ids.into_iter().filter_map(|id| self.state.fonts.blob_by_id(id))
    }

    /// What Rune has to have behind the font added last, or not at all.
    pub(super) fn outdone_blobs(&self, families: &[String]) -> (Vec<u64>, Vec<FontBlob>) {
        if self.rules != Rules::CoreText {
            return Default::default();
        }
        let faces = families.iter().filter_map(|name| self.by_name.get(&name.to_lowercase()));
        let faces = faces.flat_map(|&at| &self.families[at].faces);
        let variable: Vec<_> = faces.filter(|face| !face.instance.is_empty()).map(|face| face.blob).collect();
        let newest = self.own_faces.keys().map(|&(id, _)| id).max();
        let again: Vec<_> =
            self.app_blobs().filter(|blob| Some(blob.id()) != newest && variable.contains(&blob.id())).collect();
        let gone = self.own_faces.keys().map(|&(id, _)| id).filter(|&id| !self.has_style(id));
        (gone.chain(again.iter().map(FontBlob::id)).collect(), again)
    }

    fn has_style(&self, blob: u64) -> bool {
        self.families.iter().flat_map(|family| &family.faces).any(|face| face.blob == blob)
    }
}
