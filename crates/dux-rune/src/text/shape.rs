//! Shaped text: what doesn't depend on the width it is laid out in.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use dux_scene::{Caps, FontSpec, TextSpan};
use rune_text::engine::{AnalysisMode, BaseDirection, LineBreakConfig, ShapedParagraph, SpanInput, Whitespace};
use rune_text::fonts::blob::FontData;
#[cfg(target_os = "linux")]
use rune_text::fonts::script_fonts::is_cjk_common_char;

use smallvec::SmallVec;

use rune_unicode::{BidiClass, LineBreakOptions, LineBreakStrictness, line_break_boundaries};

use super::cache::{Fx, hash_of};
use super::fonts::{Face, Font, Fonts, Rules, UNIT, fixed, to_units};
use super::words;

/// Lower case letters of small capitals draw as capitals of this size.
const SMALL_CAPS: f32 = 0.7;
const SOFT_HYPHEN: &[u8] = "\u{ad}".as_bytes();

pub mod flag {
    pub const SPACE: u8 = 1;
    pub const NEWLINE: u8 = 2;
    pub const TAB: u8 = 4;
    /// Not where a character starts: the inside of a ligature.
    pub const INSIDE: u8 = 8;
    /// A line may break before it.
    pub const BREAK: u8 = 16;
    /// A soft hyphen: 0 wide, and its glyph only shows where a line breaks after it.
    pub const SOFT: u8 = 32;
}

/// The bits of [`flag`].
const FLAGS: u32 = 6;
/// In place of the glyph of a cluster that has none.
const NONE: u32 = u32::MAX >> FLAGS;

#[derive(Clone, Copy, Debug)]
pub struct Cluster {
    /// Where it starts, in [`UNIT`]s from the text's start, in reading order. Tabs and line ends are 0 wide.
    x: i32,
    /// Its first glyph, above its flags: where that is in the list, or without one the glyph itself.
    glyph: u32,
}

impl Cluster {
    fn new(x: i32, glyph: usize, flags: u8) -> Self {
        assert!(glyph < 1 << (32 - FLAGS), "a text of over 67 million glyphs");
        Self { x, glyph: (glyph as u32) << FLAGS | u32::from(flags) }
    }

    /// The end of a line. It has no glyph and no width.
    pub fn newline() -> Self {
        Self { x: 0, glyph: NONE << FLAGS | u32::from(flag::NEWLINE) }
    }

    pub fn unbroken(self) -> Self {
        Self { glyph: self.glyph & !u32::from(flag::BREAK), ..self }
    }

    pub fn moved(self, by: i32) -> Self {
        Self { x: self.x + by, ..self }
    }
}

/// A glyph around its cluster's left edge and the baseline, in pixels, y down.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub id: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub clusters: Range<u32>,
    pub face: Rc<Face>,
    /// Ascent, descent and leading for the line's height, in [`UNIT`]s. Small capitals leave them those of the full size.
    pub height: [i32; 3],
    /// Odd when it reads right to left.
    pub level: u8,
    /// Index of the span it is in, or [`NO_SPAN`].
    pub span: u32,
}

pub const NO_SPAN: u32 = u32::MAX;

/// The spans of a text with their fonts.
#[derive(Clone, Debug, Default)]
pub struct Spans {
    pub list: Rc<[TextSpan]>,
    pub fonts: Vec<Rc<Font>>,
}

#[derive(Debug)]
pub struct Shaped {
    pub text: Rc<str>,
    pub font: Rc<Font>,
    pub spans: Spans,
    pub runs: SmallVec<[Run; 1]>,
    /// One more than there are, for the end.
    clusters: Vec<Cluster>,
    /// Where each starts in the text. Empty when all are a byte long.
    bytes: Vec<u32>,
    /// Empty when `packed`: no cluster has more than one, and they hold them.
    glyphs: Vec<u32>,
    packed: bool,
    /// The glyphs that aren't at their cluster's left on the baseline, by their place in the list or else by their
    /// cluster, and where they are.
    moved: Vec<(u32, [f32; 2])>,
    pub right_to_left: bool,
    pub tabs: bool,
    /// Has soft hyphens.
    pub soft: bool,
    /// The widest line without wrapping, once known. Not kept with tabs or soft hyphens, which depend on the lines.
    /// With whether line feeds end paragraphs.
    pub natural: Cell<Option<(i32, bool)>>,
    /// A hash of the glyphs, or 0 while that isn't known.
    pub looks: Cell<u64>,
    /// The hard lines, as cluster ranges without the line end.
    pub paragraphs: SmallVec<[Range<u32>; 1]>,
}

impl Shaped {
    /// Of which the runs and clusters are still to come.
    pub fn new(text: Rc<str>, font: Rc<Font>, spans: Spans) -> Self {
        Self {
            clusters: Vec::with_capacity(text.len() + 1),
            text,
            font,
            spans,
            runs: SmallVec::new(),
            bytes: Vec::new(),
            glyphs: Vec::new(),
            packed: true,
            moved: Vec::new(),
            right_to_left: false,
            tabs: false,
            soft: false,
            natural: Cell::new(None),
            looks: Cell::new(0),
            paragraphs: SmallVec::new(),
        }
    }

    /// Equal for the same glyphs of the same fonts.
    pub fn looks(&self) -> u64 {
        if self.looks.get() == 0 {
            let face = |f: &Face| (f.data.data.id(), f.data.index, f.size.to_bits(), f.coords_key, f.oblique, f.bold);
            let fonts = hash_of(self.runs.iter().map(|r| (face(&r.face), r.clusters.start)).collect::<Vec<_>>());
            let mut h = Fx::default();
            h.write_u64(fonts);
            // Most texts have them here, see `packed`.
            self.clusters.iter().for_each(|c| h.write_u32(c.glyph >> FLAGS));
            self.glyphs.iter().for_each(|g| h.write_u32(*g));
            self.looks.set(h.finish() | 1);
        }
        self.looks.get()
    }

    pub fn is_of(&self, text: &str, font: u64, spans: &[TextSpan]) -> bool {
        self.font.hash == font && *self.text == *text && *self.spans.list == *spans
    }

    pub fn weight(&self) -> usize {
        let bytes = self.clusters.len() * 8 + (self.bytes.len() + self.glyphs.len()) * 4 + self.moved.len() * 12;
        256 + self.text.len() + bytes + self.runs.len() * 40 + self.spans.list.len() * 250
    }

    /// Where a cluster starts in the text.
    pub fn byte(&self, c: u32) -> usize {
        self.bytes.get(c as usize).map_or(c as usize, |&b| b as usize)
    }

    pub fn width(&self, c: Range<u32>) -> i32 {
        self.clusters[c.end as usize].x - self.clusters[c.start as usize].x
    }

    /// Clusters without the end.
    pub fn len(&self) -> u32 {
        self.clusters.len() as u32 - 1
    }

    pub fn span(&self, run: &Run) -> Option<&TextSpan> {
        self.spans.list.get(run.span as usize)
    }

    pub fn font_of(&self, run: &Run) -> &Rc<Font> {
        self.spans.fonts.get(run.span as usize).unwrap_or(&self.font)
    }

    pub fn flags(&self, c: u32) -> u8 {
        (self.clusters[c as usize].glyph & ((1 << FLAGS) - 1)) as u8
    }

    pub fn glyphs(&self, c: u32) -> impl DoubleEndedIterator<Item = Glyph> + ExactSizeIterator {
        let at = |c: u32| self.clusters[c as usize].glyph >> FLAGS;
        let own = self.packed.then(|| at(c));
        let all = own.map_or_else(|| at(c)..at(c + 1), |g| c..c + u32::from(g != NONE));
        all.map(move |i| {
            let moved = |_| self.moved.binary_search_by_key(&i, |m| m.0).ok();
            let [x, y] = self.moved.first().and_then(moved).map_or([0.0; 2], |m| self.moved[m].1);
            Glyph { id: own.unwrap_or_else(|| self.glyphs[i as usize]), x, y }
        })
    }

    /// Puts the glyphs where their places are, if there is one to a cluster at most.
    pub fn pack(&mut self) {
        let one = |c: &[Cluster]| (c[1].glyph >> FLAGS) - (c[0].glyph >> FLAGS) <= 1;
        if self.packed || !self.clusters.windows(2).all(one) || self.glyphs.iter().any(|&g| g >= NONE) {
            return;
        }
        let mut moved = self.moved.iter_mut().peekable();
        for c in 0..self.clusters.len() {
            let at = self.clusters[c].glyph >> FLAGS;
            let next = self.clusters.get(c + 1).map_or(at, |n| n.glyph >> FLAGS);
            if let Some(m) = moved.next_if(|m| m.0 == at && next > at) {
                m.0 = c as u32;
            }
            let id = if next > at { self.glyphs[at as usize] } else { NONE };
            let at = &mut self.clusters[c].glyph;
            *at = id << FLAGS | *at & ((1 << FLAGS) - 1);
        }
        self.glyphs = Vec::new();
        self.packed = true;
    }

    pub fn is_packed(&self) -> bool {
        self.packed
    }

    /// Lists the glyphs, for more to come.
    fn unpack(&mut self) {
        if !std::mem::take(&mut self.packed) {
            return;
        }
        self.glyphs.reserve(self.clusters.capacity());
        let mut moved = self.moved.iter_mut().peekable();
        for (c, cluster) in self.clusters.iter_mut().enumerate() {
            let at = self.glyphs.len() as u32;
            if let Some(m) = moved.next_if(|m| m.0 == c as u32) {
                m.0 = at;
            }
            let id = cluster.glyph >> FLAGS;
            self.glyphs.extend((id != NONE).then_some(id));
            cluster.glyph = at << FLAGS | cluster.glyph & ((1 << FLAGS) - 1);
        }
    }

    /// Adds clusters that hold their glyphs, moved by `x`. `starts` says where they are from `byte` on, when they aren't
    /// a byte each.
    pub fn extend(&mut self, all: &[Cluster], starts: Option<&[u8]>, byte: u32, x: i32) {
        if self.packed && self.bytes.is_empty() && starts.is_none() && self.clusters.len() as u32 == byte {
            self.clusters.extend(all.iter().map(|c| c.moved(x)));
            return;
        }
        for (i, c) in all.iter().enumerate() {
            let byte = byte + starts.map_or(i as u32, |s| s[i].into());
            let (flags, mut glyph) = ((c.glyph & ((1 << FLAGS) - 1)) as u8, c.glyph >> FLAGS);
            if !self.packed {
                let at = self.glyphs.len() as u32;
                self.glyphs.extend((glyph != NONE).then_some(glyph));
                glyph = at;
            }
            self.push_cluster(byte, c.x + x, glyph as usize, flags);
        }
    }

    /// Moves the glyph of a cluster that holds it.
    pub fn move_glyph(&mut self, cluster: u32, by: [f32; 2]) {
        let at = if self.packed { cluster } else { self.clusters[cluster as usize].glyph >> FLAGS };
        self.moved.push((at, by));
    }

    /// A line may break before the cluster.
    pub fn break_before(&mut self, cluster: u32) {
        self.clusters[cluster as usize].glyph |= u32::from(flag::BREAK);
    }

    /// What was pushed so far, without an end.
    pub fn pushed(&self) -> &[Cluster] {
        &self.clusters
    }

    /// The way of a cluster's glyph from its place, when the clusters hold them.
    pub fn moves(&self, of: Range<u32>) -> impl Iterator<Item = (u32, [f32; 2])> {
        let from = self.moved.partition_point(|m| m.0 < of.start);
        self.moved[from..].iter().take_while(move |m| m.0 < of.end).copied()
    }

    fn push_glyph(&mut self, g: Glyph) {
        if g.x != 0.0 || g.y != 0.0 {
            self.moved.push((self.glyphs.len() as u32, [g.x, g.y]));
        }
        self.glyphs.push(g.id);
    }

    /// Of the cluster that starts at `byte`.
    fn push_cluster(&mut self, byte: u32, x: i32, glyph: usize, flags: u8) {
        let at = self.clusters.len() as u32;
        if byte != at && self.bytes.is_empty() {
            self.bytes = Vec::with_capacity(self.clusters.capacity());
            self.bytes.extend(0..at);
        }
        if byte != at || !self.bytes.is_empty() {
            self.bytes.push(byte);
        }
        self.clusters.push(Cluster::new(x, glyph, flags));
    }

    /// Pushes the end of the text.
    pub fn end(&mut self, x: i32) {
        let glyph = if self.packed { NONE as usize } else { self.glyphs.len() };
        self.push_cluster(self.text.len() as u32, x, glyph, flag::BREAK);
    }

    pub fn run_at(&self, c: u32) -> usize {
        self.runs.partition_point(|r| r.clusters.end <= c)
    }

    /// The end of the unit `c` starts: a ligature doesn't come apart.
    pub fn unit_end(&self, c: u32) -> u32 {
        let mut e = c + 1;
        while self.flags(e) & flag::INSIDE != 0 {
            e += 1;
        }
        e
    }

    /// What a line that ends before `end` is wider than its clusters: the overhang of the last glyph, and the hyphen
    /// if it breaks at a soft one.
    pub fn tail(&self, end: u32) -> i32 {
        let mut c = end - 1;
        while c > 0 && self.flags(c) & flag::INSIDE != 0 {
            c -= 1;
        }
        if self.flags(c) & (flag::SPACE | flag::TAB | flag::NEWLINE) != 0 {
            return 0;
        }
        let Some(run) = self.runs.get(self.run_at(c)) else { return 0 };
        // The Devanagari short i is shaped before the consonant. Qt uses
        // the sign's bearing even though it is first in visual order.
        let mut glyphs = self.glyphs(c);
        let pre_base =
            cfg!(target_os = "linux") && glyphs.len() > 1 && self.text[..self.byte(end)].ends_with('\u{93f}');
        let Some(g) = (if pre_base { glyphs.next() } else { glyphs.next_back() }) else { return 0 };
        match (self.flags(c) & flag::SOFT != 0, self.hyphen(end)) {
            (true, 0) => 0,
            (_, hyphen) => hyphen + run.face.overhang(g.id),
        }
    }

    /// The width of the hyphen a line that breaks before `end` gets, if any.
    pub fn hyphen(&self, end: u32) -> i32 {
        let last = end as usize + 1 == self.clusters.len();
        if !self.soft
            || end == 0
            || last
            || self.flags(end - 1) & flag::SOFT == 0
            || self.flags(end) & flag::NEWLINE != 0
        {
            return 0;
        }
        self.glyphs(end - 1).last().map_or(0, |g| self.runs[self.run_at(end - 1)].face.set_width(g.id))
    }
}

pub fn hash_font(f: &FontSpec) -> u64 {
    let mut h = Fx::default();
    for name in &f.families {
        name.hash(&mut h);
    }
    h.write_u32(f.pixel_size.to_bits());
    h.write_u64(
        u64::from(f.weight)
            | u64::from(f.stretch) << 16
            | (f.caps as u64) << 32
            | (f.hinting as u64) << 40
            | [f.italic, f.underline, f.overline, f.strikeout, f.kerning, f.typographic_line]
                .iter()
                .enumerate()
                .fold(0, |a, (i, &b)| a | u64::from(b) << (48 + i)),
    );
    h.write_u64(u64::from(f.letter_spacing.to_bits()) << 32 | u64::from(f.word_spacing.to_bits()));
    for (tag, v) in &f.features {
        h.write_u64(u64::from(u32::from_le_bytes(*tag)) << 32 | u64::from(*v));
    }
    for (tag, v) in &f.axes {
        h.write_u64(u64::from(u32::from_le_bytes(*tag)) << 32 | u64::from(v.to_bits()));
    }
    h.finish()
}

/// `text` as it is drawn, the bytes of it to shape apart with their scale, where each segment ends in it, and for each
/// byte of it where it came from, when that isn't the same place. Like Qt, one character stays one: `ß` has no capital.
struct Cased<'a> {
    text: Cow<'a, str>,
    apart: Vec<(Range<usize>, f32)>,
    ends: Vec<usize>,
    origin: Vec<u32>,
}

/// A stretch of the text and its span, if any.
type Segment = (Range<usize>, u32);

fn segments(text: &str, spans: &[TextSpan]) -> Vec<Segment> {
    let mut out = Vec::with_capacity(spans.len() * 2 + 1);
    let mut at = 0;
    for (i, s) in spans.iter().enumerate() {
        let r = s.range.clone();
        assert!(at <= r.start && r.start <= r.end && text.get(r.clone()).is_some(), "bad range of a text span: {r:?}");
        if at < r.start {
            out.push((at..r.start, NO_SPAN));
        }
        if !r.is_empty() {
            out.push((r.clone(), i as u32));
        }
        at = r.end;
    }
    if at < text.len() || out.is_empty() {
        out.push((at..text.len(), NO_SPAN));
    }
    out
}

fn cased<'a>(text: &'a str, segments: &[Segment], caps: impl Fn(u32) -> Caps) -> Cased<'a> {
    if segments.iter().all(|s| caps(s.1) == Caps::Mixed) {
        let ends = segments.iter().map(|s| s.0.end).collect();
        return Cased { text: text.into(), apart: Vec::new(), ends, origin: Vec::new() };
    }
    let one = |mut it: Box<dyn Iterator<Item = char>>, c| match (it.next(), it.next()) {
        (Some(u), None) => u,
        _ => c,
    };
    let upper = |c: char| one(Box::new(c.to_uppercase()), c);
    let (mut out, mut apart, mut origin) =
        (String::with_capacity(text.len()), Vec::<(Range<usize>, f32)>::new(), Vec::new());
    let mut ends = Vec::with_capacity(segments.len());
    let mut word = false;
    for (range, span) in segments {
        let caps = caps(*span);
        let from = out.len();
        for (i, c) in text[range.clone()].char_indices() {
            let i = range.start + i;
            let drawn = match caps {
                Caps::AllUppercase | Caps::SmallCaps => upper(c),
                Caps::AllLowercase => one(Box::new(c.to_lowercase()), c),
                Caps::Capitalize if !word => upper(c),
                _ => c,
            };
            let first = !word;
            word = c.is_alphanumeric() || (word && matches!(c, '\'' | '\u{2019}'));
            let at = out.len();
            out.push(drawn);
            origin.extend((at..out.len()).map(|_| i as u32));
            if caps == Caps::SmallCaps && drawn != c {
                match apart.last_mut() {
                    Some((r, _)) if r.end == at && at > from => r.end = out.len(),
                    _ => apart.push((at..out.len(), SMALL_CAPS)),
                }
            }
            // Qt doesn't kern the letter it makes a capital.
            if caps == Caps::Capitalize && first && word {
                apart.push((at..out.len(), 1.0));
            }
        }
        ends.push(out.len());
    }
    origin.push(text.len() as u32);
    if out.len() == text.len() && out.char_indices().map(|c| c.0).eq(text.char_indices().map(|c| c.0)) {
        // Every character kept its length, so the offsets hold as they are.
        origin.clear();
    }
    Cased { text: out.into(), apart, ends, origin }
}

/// That of the first strong character, for all lines of the text.
fn direction(text: &str) -> BaseDirection {
    if text.is_ascii() {
        return BaseDirection::Ltr;
    }
    let mut isolated = 0;
    for c in text.chars() {
        match rune_unicode::lookup(c).bidi_class() {
            BidiClass::LeftToRight if isolated == 0 => return BaseDirection::Ltr,
            BidiClass::RightToLeft | BidiClass::ArabicLetter if isolated == 0 => return BaseDirection::Rtl,
            BidiClass::FirstStrongIsolate | BidiClass::LeftToRightIsolate | BidiClass::RightToLeftIsolate => {
                isolated += 1;
            }
            BidiClass::PopDirectionalIsolate => isolated = (isolated - 1).max(0),
            _ => {}
        }
    }
    BaseDirection::Ltr
}

/// Cuts `segments` where a part of them shapes apart: `f` gets the range, the segment's span and its place in `apart`.
fn parts(segments: &[Segment], apart: &[Range<usize>], mut f: impl FnMut(Range<usize>, u32, Option<usize>)) {
    let mut next = 0;
    for (range, span) in segments {
        let mut at = range.start;
        while at < range.end {
            while apart.get(next).is_some_and(|a| a.end <= at) {
                next += 1;
            }
            let (end, own) = match apart.get(next) {
                Some(a) if a.start <= at => (a.end.min(range.end), Some(next)),
                Some(a) => (a.start.min(range.end), None),
                None => (range.end, None),
            };
            f(at..end, *span, own);
            at = end;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Metrics {
    Primary,
    Replacement,
    Continuation,
}

pub fn shape(fonts: &mut Fonts, text: Rc<str>, font: &Rc<Font>, spans: Spans) -> Shaped {
    let source = text.clone();
    let font_of = |span: u32| spans.fonts.get(span as usize).unwrap_or(font);
    let is_object = |span: u32| spans.list.get(span as usize).is_some_and(|s| s.object.is_some());
    let mut segments = segments(&source, &spans.list);
    let cased = cased(&source, &segments, |s| font_of(s).spec.caps);
    let mut at = 0;
    for (segment, &end) in segments.iter_mut().zip(&cased.ends) {
        segment.0 = at..end;
        at = end;
    }
    // Load missing faces before choosing script runs.
    let mut fallback = false;
    for (range, span) in segments.iter().filter(|s| !is_object(s.1)) {
        fallback |= fonts.load_fallbacks(&cased.text[range.clone()], font_of(*span));
    }
    #[derive(Clone, Copy)]
    enum Part {
        #[cfg(target_os = "linux")]
        Punctuation,
        #[cfg(target_os = "linux")]
        Continuation,
        Scale(f32),
        Family {
            id: rune_text::fonts::collection::FamilyId,
            replaces: bool,
        },
    }
    let mut apart: Vec<_> = cased.apart.iter().map(|(r, k)| (r.clone(), Part::Scale(*k))).collect();
    if fallback && let Some((id, ranges)) = fonts.emoji(&cased.text) {
        for range in ranges {
            #[cfg(target_os = "linux")]
            if fonts.rules == Rules::FreeType {
                // Qt's emoji item includes directly following full stops. A colour bitmap
                // face lacks them, and falls back as a fixed-pitch family.
                let tail = &cased.text[range.end..];
                let dots = tail.len() - tail.trim_start_matches('.').len();
                if dots != 0
                    && let Some(mono) = fonts.emoji_follower()
                {
                    apart.push((range.end..range.end + dots, Part::Family { id: mono, replaces: true }));
                }
            }
            apart.push((range, Part::Family { id, replaces: true }));
        }
    }
    #[cfg(target_os = "linux")]
    if fallback && fonts.rules == Rules::FreeType {
        // Alone, fullwidth and CJK punctuation would get the Chinese font in every language.
        let script_of = |ch| match rune_unicode::script(ch) {
            s if is_cjk_common_char(ch, s) => rune_unicode::Script::Han,
            s => s,
        };
        for (range, span) in segments.iter().filter(|s| !is_object(s.1)) {
            let mut chars = cased.text[range.clone()].char_indices().peekable();
            let mut leading = Some(range.start);
            while let Some((at, ch)) = chars.next() {
                if ch.is_ascii() {
                    if ch.is_ascii_alphabetic() || ch.is_ascii_control() {
                        leading = None;
                    }
                    continue;
                }
                let start = leading.take().unwrap_or(range.start + at);
                let script = script_of(ch);
                let choice = fonts.script_family(font_of(*span), ch, script);
                let indic = choice.is_some_and(|(_, replaces)| replaces);
                // An Indic font with the required shaping tables replaces the primary
                // for the script item. Common signs and digits then use that face too.
                use rune_unicode::Script::*;
                while let Some(&(_, c)) = chars.peek() {
                    let next = script_of(c);
                    if next != script
                        && !(indic && (next == Inherited || (next == Common && c.is_ascii() && !c.is_ascii_control())))
                    {
                        break;
                    }
                    chars.next();
                }
                let end = chars.peek().map_or(range.end, |(i, _)| range.start + i);
                // Common punctuation still belongs to the preceding script item in Qt.
                // Keep it in the primary font but end kerning before Latin resumes.
                if matches!(script, Hebrew | Arabic) {
                    let tail = &cased.text[end..range.end];
                    let rest = tail.trim_start_matches(|c: char| c.is_ascii_punctuation());
                    if rest.len() < tail.len() && rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                        apart.push((end..range.end - rest.len(), Part::Punctuation));
                    }
                }
                let Some((id, _)) = choice else { continue };
                // Digits and punctuation following CJK use the primary glyphs, but
                // Qt measures them with the same script item even across a soft wrap.
                if matches!(script, Han | Hiragana | Katakana | Hangul | Bopomofo) {
                    let tail = &cased.text[end..range.end];
                    let rest = tail.trim_start_matches(|c: char| {
                        (c.is_ascii() && !c.is_ascii_alphabetic() && !c.is_ascii_control()) || c == '·'
                    });
                    if !tail[..tail.len() - rest.len()].trim().is_empty() {
                        apart.push((end..range.end - rest.len(), Part::Continuation));
                    }
                }
                let from = if indic { start } else { range.start + at };
                apart.push((from..end, Part::Family { id, replaces: indic }));
            }
        }
    }
    if fallback {
        for (range, span) in segments.iter().filter(|s| !is_object(s.1)) {
            for (r, id) in fonts.strays(&cased.text[range.clone()], font_of(*span)) {
                let r = r.start + range.start..r.end + range.start;
                if !apart.iter().any(|(a, _)| a.start < r.end && r.start < a.end) {
                    apart.push((r, Part::Family { id, replaces: false }));
                }
            }
        }
    }
    apart.sort_by_key(|a| a.0.start);
    let base = input(fonts, font);
    let mut inputs: Vec<SpanInput<'_>> = Vec::new();
    // The span of each input, by its number: 0 is the base.
    let mut owner = vec![(NO_SPAN, Metrics::Primary)];
    if segments.len() > 1 || segments[0].1 != NO_SPAN || !apart.is_empty() {
        let ranges: Vec<Range<usize>> = apart.iter().map(|a| a.0.clone()).collect();
        parts(&segments, &ranges, |range, span, own| {
            if span == NO_SPAN && own.is_none() {
                return;
            }
            let font = font_of(span);
            let mut i = if span == NO_SPAN { base.clone() } else { input(fonts, font) };
            i.range = range;
            i.span_id = owner.len() as u32;
            // Rune shapes alike spans as one, but Qt ends kerning and ligatures at each. This number is only carried
            // along to the run, so it keeps them apart and tells whose a run is.
            i.mono_shift_px = i.span_id as f32;
            let mut metrics = Metrics::Primary;
            match own.map(|a| apart[a].1) {
                #[cfg(target_os = "linux")]
                Some(Part::Punctuation) => {}
                #[cfg(target_os = "linux")]
                Some(Part::Continuation) => metrics = Metrics::Continuation,
                Some(Part::Scale(scale)) => {
                    i.font_size *= scale;
                    if scale < 1.0 {
                        // Qt has them in whole pixels.
                        i.font_size = (i.font_size + 1e-3).floor().max(1.0);
                    }
                    if font.spec.caps == Caps::Capitalize {
                        i.features = &font.unkerned;
                    }
                }
                Some(Part::Family { id, replaces }) => {
                    if replaces {
                        metrics = Metrics::Replacement;
                    }
                    i.families = fonts.preferred_stack(id, font);
                    #[cfg(target_os = "linux")]
                    if fonts.rules == Rules::FreeType
                        && font.spec.weight != 400
                        && fonts.matches_regular_style(font, id)
                    {
                        i.weight = rune_text::fonts::locale::FontWeight::new(400.);
                    }
                }
                None => {}
            }
            inputs.push(i);
            owner.push((span, metrics));
        });
    }
    let direction = direction(&cased.text);
    let mut out = Shaped::new(text, font.clone(), spans.clone());
    out.right_to_left = direction == BaseDirection::Rtl;
    // Words come up again as they are when nothing cuts into them, and each byte stays where it was.
    let is_plain = inputs.is_empty() && cased.origin.is_empty() && !out.right_to_left;
    // Each hard line apart. The shaper's work on a run grows faster than the run.
    let (mut start, mut x) = (0, 0);
    let mut inputs = &inputs[..];
    let mut own: Vec<SpanInput<'_>> = Vec::new();
    for line in cased.text.split_inclusive('\n') {
        let end = start + line.len();
        if is_plain && words::add(fonts, &mut out, line, start, &mut x) {
            start = end;
            continue;
        }
        inputs = &inputs[inputs.partition_point(|i| i.range.end <= start)..];
        own.clear();
        own.extend(inputs.iter().take_while(|i| i.range.start < end).map(|i| {
            let range = i.range.start.max(start) - start..i.range.end.min(end) - start;
            SpanInput { range, ..i.clone() }
        }));
        let para = fonts.engine.shape_paragraph(
            line,
            &base,
            &own,
            &[],
            &[],
            direction,
            AnalysisMode::default(),
            LineBreakConfig::default(),
            false,
            &fonts.state.fonts,
        );
        let from = out.clusters.len();
        convert(fonts, &mut out, &para, start as u32, &mut x, &cased.origin, &owner);
        ascii_breaks(&mut out, from, &para, line);
        start = end;
    }
    out.end(x);
    let mut start = 0;
    let last = out.len();
    for c in 0..last {
        if out.flags(c) & flag::NEWLINE != 0 {
            out.paragraphs.push(start..c);
            start = c + 1;
        }
    }
    out.paragraphs.push(start..last);
    out.pack();
    out.runs.shrink_to_fit();
    out.paragraphs.shrink_to_fit();
    out.clusters.shrink_to_fit();
    out.bytes.shrink_to_fit();
    out.glyphs.shrink_to_fit();
    out.moved.shrink_to_fit();
    out
}

/// Has Rune leave out ligatures and is too little to be seen. It would not space joined scripts, as Qt does, so
/// [`convert`] adds what was asked for.
const NO_LIGATURES: f32 = 1e-5;

pub fn input<'a>(fonts: &Fonts, font: &'a Font) -> SpanInput<'a> {
    let mut i = SpanInput::plain(fonts.stack(font), font.spec.pixel_size);
    i.weight = font.attrs.weight;
    i.width = font.attrs.width;
    i.font_style = font.attrs.style;
    i.letter_spacing = if font.spec.letter_spacing == 0.0 { 0.0 } else { NO_LIGATURES };
    i.features = &font.features;
    i.variations = &font.variations;
    i
}

/// Adds a hard line that starts at `start` of the text as it is drawn, and at `x`.
pub fn convert(
    fonts: &mut Fonts,
    out: &mut Shaped,
    para: &ShapedParagraph,
    start: u32,
    x: &mut i32,
    origin: &[u32],
    owner: &[(u32, Metrics)],
) {
    out.unpack();
    let source = |b: u32| origin.get((start + b) as usize).copied().unwrap_or(start + b);
    let (base, spans) = (out.font.clone(), out.spans.clone());
    let first = out.clusters.len() as u32;
    for (ri, run) in para.runs.iter().enumerate() {
        let (span, metrics) = owner[run.mono_shift_px as usize];
        let font = spans.fonts.get(span as usize).unwrap_or(&base);
        let object = spans.list.get(span as usize).and_then(|s| s.object.map(|o| (o, s.rise)));
        let quantize = |v: f32| if font.whole { v.round() as i32 * UNIT as i32 } else { fixed(v) };
        let spacing = font.spec.letter_spacing;
        let letter_spacing = to_units(spacing.into());
        let word_spacing = to_units(font.spec.word_spacing.into());
        let sf = &para.faces[run.face_id as usize];
        let data = FontData::new(sf.blob.clone(), sf.index);
        let shaped = para.run_coords(ri);
        let shaped = if shaped.iter().all(|&c| c == 0) { &[][..] } else { shaped };
        let coords = &fonts.coords(font, &data, run.font_size, shaped)[..];
        let skew = sf.synthesis.skew().is_some() || font.leant && !fonts.leaning_axes(&data).is_empty();
        let face = fonts.face(font, &data, run.font_size, coords, skew);
        let base_face = match fonts.rules {
            Rules::FreeType => None,
            Rules::CoreText => Some(fonts.face(font, &data, run.font_size, shaped, face.oblique)),
        };
        let mut height = match object {
            Some((size, rise)) => [(size.h + f64::from(rise)).max(0.0), f64::from(-rise).max(0.0), 0.0].map(to_units),
            // What the font itself lacks makes a line higher but never lower, except for emoji.
            None if (base_face.is_some() && !face.is_bitmap())
                || (base_face.is_none()
                    && metrics != Metrics::Replacement
                    && run.font_size == font.spec.pixel_size
                    && font.face.as_ref().is_some_and(|f| !Rc::ptr_eq(f, &face))) =>
            {
                let (own, of) = (face.height(), font.face.as_ref().map_or([0; 3], |f| f.height()));
                [own[0].max(of[0]), own[1].max(of[1]), of[2]]
            }
            None if run.font_size == font.spec.pixel_size => face.height(),
            None => fonts.face(font, &data, font.spec.pixel_size, coords, face.oblique).height(),
        };
        if metrics == Metrics::Continuation
            && let Some(previous) = out.runs.last()
        {
            for (metric, prior) in height[..2].iter_mut().zip(previous.height) {
                *metric = (*metric).max(prior);
            }
        }
        out.runs.push(Run {
            clusters: first + run.cluster_start..first + run.cluster_end,
            face: face.clone(),
            height,
            level: run.bidi_level.to_u8(),
            span,
        });
        let mut i = run.cluster_start as usize;
        while i < run.cluster_end as usize {
            let c = &para.clusters[i];
            let mut end = i + 1;
            while end < run.cluster_end as usize && para.clusters[end].is_ligature_cont() {
                end += 1;
            }
            let space = c.whitespace();
            let mut flags = match space {
                Whitespace::Newline => flag::NEWLINE,
                Whitespace::Tab => flag::TAB | flag::SPACE,
                Whitespace::Space => flag::SPACE,
                _ => 0,
            };
            if c.is_soft_wrap_before() {
                flags |= flag::BREAK;
            }
            let glyph = out.glyphs.len();
            let mut advance = 0;
            if let Some((size, _)) = object {
                advance = if i == run.cluster_start as usize { to_units(size.w) } else { 0 };
                flags &= flag::BREAK;
            } else if flags & (flag::NEWLINE | flag::TAB) != 0 {
                out.tabs |= flags & flag::TAB != 0;
            } else if out.text.as_bytes()[source(c.byte_start) as usize..].starts_with(SOFT_HYPHEN) {
                flags |= flag::SOFT;
                out.soft = true;
                out.glyphs.extend(face.glyph_of('-'));
            } else {
                let raw = para.atom_raw_advance(i, end) + spacing;
                // Of the glyphs so far, and what the shaper has them at.
                let (mut own, mut seen) = (0, 0.0);
                if c.is_inline_glyph() {
                    out.glyphs.push(c.glyph_data);
                    if let Some(base) = &base_face {
                        (own, seen) = (face.respaced(base, c.glyph_data, raw), raw);
                    }
                } else {
                    let at = c.glyph_data as usize;
                    let mut pen = 0.0;
                    let of = &para.glyphs[at..at + para.cluster_glyph_len(i)];
                    for (n, g) in of.iter().enumerate() {
                        let shaped = if n + 1 == of.len() { g.advance + spacing } else { g.advance };
                        out.push_glyph(Glyph { id: g.id, x: pen + g.x, y: g.y });
                        if let Some(base) = &base_face {
                            own += face.respaced(base, g.id, shaped);
                            pen = own as f32 / UNIT as f32;
                        } else {
                            pen += shaped;
                        }
                        seen += shaped;
                    }
                }
                let bitmap = out.glyphs.get(glyph).and_then(|&g| face.bitmap_advance(g));
                let bitmap = bitmap.map(|a| a + spacing);
                advance = match (bitmap, &base_face) {
                    (Some(a), _) => quantize(a),
                    (None, Some(_)) => own + to_units((raw - seen).into()),
                    (None, None) if font.whole => quantize(raw),
                    // A mark.
                    (None, None) if raw == 0.0 => 0,
                    (None, None) => {
                        // Kerning is rounded for itself.
                        let glyphs = out.glyphs[glyph..].iter().map(|&g| face.exact_advance(g));
                        let (own, whole) = glyphs.fold((0.0, 0), |(a, b), (v, n)| (a + v, b + n));
                        whole + face.kerning(raw - spacing - own) + letter_spacing
                    }
                };
            }
            if letter_spacing != 0 && c.byte_len > 3 {
                let from = source(c.byte_start) as usize;
                let to = source(c.byte_start + u32::from(c.byte_len)) as usize;
                if let Some(cluster) = out.text.get(from..to) {
                    let extra = cluster.chars().skip(1).filter(|&ch| ch == '\u{200c}').count();
                    advance += letter_spacing * extra as i32;
                }
            }
            if flags & flag::SPACE != 0
                && word_spacing != 0
                && para.clusters.get(end).is_none_or(|n| n.whitespace() != Whitespace::Space)
            {
                advance += word_spacing;
            }
            let n = (end - i) as i32;
            // Caret stops divide a ligature. Its ink starts at the left of the whole
            // unit, even when the first logical stop is the rightmost one.
            if n > 1 && run.bidi_level.to_u8() & 1 != 0 {
                let shift = (advance / n - advance) as f32 / UNIT as f32;
                let first = out.moved.partition_point(|m| m.0 < glyph as u32);
                for (moved, g) in (first..).zip(glyph as u32..out.glyphs.len() as u32) {
                    if let Some(m) = out.moved.get_mut(moved).filter(|m| m.0 == g) {
                        m.1[0] += shift;
                    } else {
                        out.moved.insert(moved, (g, [shift, 0.]));
                    }
                }
            }
            for k in 0..n {
                let first = k == 0;
                let byte = source(para.clusters[i + k as usize].byte_start);
                let (glyph, flags) = if first { (glyph, flags) } else { (out.glyphs.len(), flag::INSIDE) };
                out.push_cluster(byte, *x + advance * k / n, glyph, flags);
            }
            *x += advance;
            i = end;
        }
    }
}

/// How Qt breaks lines.
pub fn breaks() -> LineBreakOptions {
    LineBreakOptions { strictness: LineBreakStrictness::Normal, ..Default::default() }
}

/// The engine breaks between ASCII characters by Chromium's table, which keeps addresses and paths whole. Qt goes by
/// Unicode's rules alone.
pub fn ascii_breaks(out: &mut Shaped, from: usize, para: &ShapedParagraph, text: &str) {
    let clusters = &mut out.clusters[from..];
    if text.strip_suffix('\n').unwrap_or(text).bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ') {
        return;
    }
    let mut breaks = line_break_boundaries(text, breaks()).peekable();
    for (c, shaped) in clusters.iter_mut().zip(&para.clusters) {
        let at = shaped.byte_start as usize;
        while breaks.next_if(|&b| b < at).is_some() {}
        if at > 0 && c.glyph & u32::from(flag::INSIDE) == 0 && text.as_bytes()[at - 1..=at].is_ascii() {
            let here = if breaks.peek() == Some(&at) { flag::BREAK } else { 0 };
            c.glyph = c.glyph & !u32::from(flag::BREAK) | u32::from(here);
        }
    }
}

thread_local! {
    static TOLD: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

/// Says once that something can't be drawn, so it isn't silently left out.
pub fn say_once(what: &'static str) {
    TOLD.with_borrow_mut(|told| {
        if !told.contains(&what) {
            told.push(what);
            eprintln!("dux-rune: {what}");
        }
    });
}
