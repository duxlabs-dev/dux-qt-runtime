//! The words of long texts, shaped once for a font.
//!
//! Most words of a text come again, and shaping is most of what a text costs. Where no rule of the font looks across a
//! space, a line is its words side by side. Any line that something else could happen in is shaped as a whole.

use std::ops::Range;
use std::rc::Rc;

use rune_text::engine::{AnalysisMode, BaseDirection, LineBreakConfig};
use rune_unicode::line_break_boundaries;

use super::cache::{Fx, FxMap};
use super::fonts::{Face, Font, Fonts, to_units};
use super::shape::{self, Cluster, NO_SPAN, Run, Shaped, Spans, flag};
use super::spaces::Edges;

/// Shorter lines aren't worth keeping the words of.
const SHORT: usize = 40;
/// Bytes of the longest word that is kept.
const LONG: usize = 250;
/// Bytes of new words to shape at once. In a longer text Rune's own shortcut finds more that it can't take.
const TOGETHER: usize = 80;
/// Clusters of all words before they start over.
const FULL: usize = 24 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Script {
    Latin,
    Greek,
    Cyrillic,
}

/// What a character may be for its line to be words.
enum Kind {
    Letter(Script),
    /// Of no script, and nothing that joins, breaks or turns what is around it.
    Other,
    Space,
    No,
}

fn kind(c: char) -> Kind {
    match c {
        ' ' => Kind::Space,
        'a'..='z' | 'A'..='Z' => Kind::Letter(Script::Latin),
        '!'..='~' => Kind::Other,
        '\u{aa}' | '\u{ba}' | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{24f}' => {
            Kind::Letter(Script::Latin)
        }
        '\u{a1}'..='\u{ac}' | '\u{ae}'..='\u{b4}' | '\u{b6}'..='\u{bf}' | '×' | '÷' => Kind::Other,
        'Α'..='Ρ' | 'Σ'..='ώ' | 'Ά' | 'Έ' | 'Ή' | 'Ί' | 'Ό' | 'Ύ' | 'Ώ' | 'ΐ' => {
            Kind::Letter(Script::Greek)
        }
        '\u{400}'..='\u{482}' | '\u{48a}'..='\u{52f}' => Kind::Letter(Script::Cyrillic),
        '\u{2012}'..='\u{2027}' | '€' | '™' => Kind::Other,
        _ => Kind::No,
    }
}

/// All that a line in the script may have.
fn chars(script: Script) -> impl Iterator<Item = char> {
    (' '..='\u{52f}').chain('\u{2012}'..='\u{2122}').filter(move |&c| match kind(c) {
        Kind::Letter(s) => s == script,
        Kind::Other | Kind::Space => true,
        Kind::No => false,
    })
}

#[derive(Debug)]
struct Word {
    text: u32,
    clusters: u32,
    moved: u32,
    len: u8,
    count: u8,
    moves: u8,
    width: i32,
    /// Its line has to be shaped as a whole.
    apart: bool,
    /// Every character is a byte.
    plain: bool,
}

/// Those of a font in a script.
#[derive(Debug)]
pub struct Words {
    script: Script,
    /// `None` when spaces keep nothing apart.
    edges: Option<Rc<Edges>>,
    /// Of all runs, and the height it gives them. Set with the first words.
    face: Option<(Rc<Face>, [i32; 3])>,
    /// A space, how wide it is, and with the word spacing.
    space: Cluster,
    space_width: i32,
    gap: i32,
    known: FxMap<u64, u32>,
    all: Vec<Word>,
    text: String,
    /// As they are in a [`Shaped`] whose clusters hold their glyphs, and where each starts in the word.
    clusters: Vec<Cluster>,
    starts: Vec<u8>,
    moved: Vec<(u8, [f32; 2])>,
    /// Of the line at hand: the words, and those not known yet.
    line: Vec<(Range<usize>, u32)>,
    new: Vec<usize>,
}

#[cfg(test)]
thread_local! {
    pub static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

const UNKNOWN: u32 = u32::MAX;

fn hash(word: &str) -> u64 {
    use std::hash::Hasher;
    let mut h = Fx::default();
    h.write(word.as_bytes());
    h.finish()
}

/// Adds a hard line that starts at `start` of the text and at `x`, if it is one of words. Otherwise nothing changed.
pub fn add(fonts: &mut Fonts, out: &mut Shaped, line: &str, start: usize, x: &mut i32) -> bool {
    let font = &out.font.clone();
    let (text, ends) = line.strip_suffix('\n').map_or((line, false), |t| (t, true));
    #[cfg(test)]
    if OFF.get() {
        return false;
    }
    if text.len() < SHORT {
        return false;
    }
    let mut script = None;
    let mut only = |s: Script| *script.get_or_insert(s) == s;
    let is_fine = |c| match kind(c) {
        Kind::Letter(s) => only(s),
        Kind::Other | Kind::Space => true,
        Kind::No => false,
    };
    if !text.chars().all(is_fine) {
        return false;
    }
    let Some(script) = script else { return false };
    // Out of its place, for the shaping of new words.
    let mut all = font.words.take();
    let at = all.iter().position(|w| w.script == script).unwrap_or_else(|| {
        all.push(Words::new(fonts, font, script));
        all.len() - 1
    });
    let added = all[at].add(fonts, out, font, (text, ends), start, x);
    font.words.replace(all);
    added
}

impl Words {
    fn new(fonts: &mut Fonts, font: &Font, script: Script) -> Self {
        let tag = match script {
            Script::Latin => *b"latn",
            Script::Greek => *b"grek",
            Script::Cyrillic => *b"cyrl",
        };
        let edges = fonts.edges(font, tag, chars(script));
        Self {
            script,
            edges,
            face: None,
            space: Cluster::newline(),
            space_width: 0,
            gap: 0,
            known: FxMap::default(),
            all: Vec::new(),
            text: String::new(),
            clusters: Vec::new(),
            starts: Vec::new(),
            moved: Vec::new(),
            line: Vec::new(),
            new: Vec::new(),
        }
    }

    fn find(&self, word: &str) -> u32 {
        let found = self.known.get(&hash(word)).copied();
        found.filter(|&i| self.text_of(i) == word.as_bytes()).unwrap_or(UNKNOWN)
    }

    fn text_of(&self, i: u32) -> &[u8] {
        let w = &self.all[i as usize];
        &self.text.as_bytes()[w.text as usize..w.text as usize + usize::from(w.len)]
    }

    fn add(
        &mut self,
        fonts: &mut Fonts,
        out: &mut Shaped,
        font: &Rc<Font>,
        (text, ends): (&str, bool),
        start: usize,
        x: &mut i32,
    ) -> bool {
        if self.edges.is_none() {
            return false;
        }
        if self.clusters.len() > FULL {
            (self.known, self.all, self.text) = Default::default();
            (self.clusters, self.starts, self.moved) = Default::default();
        }
        self.line.clear();
        self.new.clear();
        let mut at = 0;
        for word in text.split(' ') {
            let r = at..at + word.len();
            at = r.end + 1;
            if word.is_empty() {
                continue;
            }
            if word.len() > LONG {
                return false;
            }
            let i = self.find(word);
            if i == UNKNOWN {
                self.new.push(self.line.len());
            }
            self.line.push((r, i));
        }
        if !self.new.is_empty() {
            self.learn(fonts, font, text);
        }
        if self.line.iter().any(|(_, i)| *i == UNKNOWN || self.all[*i as usize].apart) {
            return false;
        }
        let Some((face, height)) = self.face.clone() else { return false };
        let first = out.pushed().len() as u32;
        let mut done = 0..0;
        for i in 0..self.line.len() {
            let (r, word) = self.line[i].clone();
            self.add_spaces(out, start + done.end..start + r.start, x);
            let at = out.pushed().len() as u32;
            let w = &self.all[word as usize];
            let of = w.clusters as usize..w.clusters as usize + usize::from(w.count);
            let starts = (!w.plain).then(|| &self.starts[of.clone()]);
            out.extend(&self.clusters[of], starts, (start + r.start) as u32, *x);
            for (c, by) in &self.moved[w.moved as usize..w.moved as usize + usize::from(w.moves)] {
                out.move_glyph(at + u32::from(*c), *by);
            }
            *x += w.width;
            if r.start > 0 && breaks(&text[done], &text[r.clone()]) {
                out.break_before(at);
            }
            done = r;
        }
        self.add_spaces(out, start + done.end..start + text.len(), x);
        if ends {
            out.extend(&[Cluster::newline()], None, (start + text.len()) as u32, *x);
        }
        out.runs.push(Run { clusters: first..out.pushed().len() as u32, face, height, level: 0, span: NO_SPAN });
        true
    }

    fn add_spaces(&self, out: &mut Shaped, at: Range<usize>, x: &mut i32) {
        for i in at.clone() {
            // The word spacing comes once.
            let (space, width) = (self.space, if i + 1 == at.end { self.gap } else { self.space_width });
            out.extend(&[space], None, i as u32, *x);
            *x += width;
        }
    }

    /// Shapes the words of the line that aren't known.
    fn learn(&mut self, fonts: &mut Fonts, font: &Rc<Font>, text: &str) {
        let new = std::mem::take(&mut self.new);
        let mut batch: Vec<Range<usize>> = Vec::new();
        let mut size = 0;
        for &i in &new {
            let r = self.line[i].0.clone();
            // It may be there twice.
            if batch.iter().any(|b| text[b.clone()] == text[r.clone()]) {
                continue;
            }
            size += r.len();
            batch.push(r);
            if size >= TOGETHER {
                self.shape(fonts, font, text, &batch);
                batch.clear();
                size = 0;
            }
        }
        self.shape(fonts, font, text, &batch);
        for &i in &new {
            self.line[i].1 = self.find(&text[self.line[i].0.clone()]);
        }
        self.new = new;
    }

    fn shape(&mut self, fonts: &mut Fonts, font: &Rc<Font>, text: &str, words: &[Range<usize>]) {
        if words.is_empty() {
            return;
        }
        // What has no script of its own takes that of the letters before it, as in the line.
        let mut joined = String::from(match self.script {
            Script::Latin => "a",
            Script::Greek => "α",
            Script::Cyrillic => "а",
        });
        for w in words {
            joined.push(' ');
            joined.push_str(&text[w.clone()]);
        }
        joined.push(' ');
        let base = shape::input(fonts, font);
        let (mode, config) = (AnalysisMode::default(), LineBreakConfig::default());
        let fallback = &fonts.state.fonts;
        let direction = BaseDirection::Ltr;
        let para =
            fonts.engine.shape_paragraph(&joined, &base, &[], &[], &[], direction, mode, config, false, fallback);
        let mut s = Shaped::new(joined.as_str().into(), font.clone(), Spans::default());
        let mut end = 0;
        shape::convert(fonts, &mut s, &para, 0, &mut end, &[], &[(NO_SPAN, shape::Metrics::Primary)]);
        shape::ascii_breaks(&mut s, 0, &para, &joined);
        s.end(end);
        s.pack();
        let is_ours = |r: &Run| match &self.face {
            Some((face, height)) => Rc::ptr_eq(face, &r.face) && *height == r.height,
            // Not one that stands in for it.
            None => font.face.as_ref().is_some_and(|f| Rc::ptr_eq(f, &r.face)),
        };
        let is_whole = s.is_packed() && matches!(&s.runs[..], [r] if r.level == 0 && is_ours(r));
        if !is_whole {
            // One of them is in the way of the others.
            if let [word] = words {
                self.keep(&text[word.clone()], None);
            } else {
                words.iter().for_each(|w| self.shape(fonts, font, text, std::slice::from_ref(w)));
            }
            return;
        }
        if self.face.is_none() {
            let r = &s.runs[0];
            self.face = Some((r.face.clone(), r.height));
            let last = s.len() - 1;
            self.gap = s.width(last..last + 1);
            self.space_width = self.gap - to_units(font.spec.word_spacing.into());
            self.space = s.pushed()[last as usize].moved(-s.width(0..last));
        }
        let ends = |from: u32| (from..).find(|&c| s.flags(c) & flag::SPACE != 0).expect("a space after each word");
        let mut c = ends(0) + 1;
        for w in words {
            let word = &text[w.clone()];
            let end = ends(c);
            self.keep(word, Some((&s, c..end)));
            c = end + 1;
        }
    }

    /// Without `shaped` it is one that its line has to be shaped as a whole for.
    fn keep(&mut self, word: &str, shaped: Option<(&Shaped, Range<u32>)>) {
        let mut w = Word {
            text: self.text.len() as u32,
            clusters: self.clusters.len() as u32,
            moved: self.moved.len() as u32,
            len: word.len() as u8,
            count: 0,
            moves: 0,
            width: 0,
            apart: true,
            plain: word.is_ascii(),
        };
        if let Some((s, of)) = shaped {
            let (from, x) = (s.byte(of.start), s.width(0..of.start));
            self.clusters.extend(s.pushed()[of.start as usize..of.end as usize].iter().map(|c| c.moved(-x)));
            // It is at the start of a line as often as after a space.
            let first = &mut self.clusters[w.clusters as usize];
            *first = first.unbroken();
            self.starts.extend(of.clone().map(|c| (s.byte(c) - from) as u8));
            self.moved.extend(s.moves(of.clone()).map(|(c, by)| ((c - of.start) as u8, by)));
            (w.count, w.moves) = (of.len() as u8, (self.moved.len() - w.moved as usize) as u8);
            w.width = s.width(of.clone());
            let ids = |mut c: Range<u32>, back: bool| {
                let id = |c| s.glyphs(c).next().map(|g| g.id);
                if back { c.rev().find_map(id) } else { c.find_map(id) }
            };
            let ends = ids(of.clone(), false).zip(ids(of, true));
            w.apart = !ends.is_some_and(|(a, b)| self.edges.as_ref().is_some_and(|e| e.are_free(a, b)));
        }
        self.known.insert(hash(word), self.all.len() as u32);
        self.text.push_str(word);
        self.all.push(w);
    }
}

/// Whether a line may break between two words that spaces are between.
fn breaks(before: &str, word: &str) -> bool {
    let ends = |c: char| c.is_ascii_alphanumeric() || matches!(c, ',' | '.' | ';' | ':');
    let c = word.chars().next().unwrap_or_default();
    // As the engine has it past a space, see [`shape::ascii_breaks`].
    if !c.is_ascii() || c.is_ascii_alphanumeric() && before.chars().next_back().is_none_or(ends) {
        return true;
    }
    // Quotes and brackets hold on to what is past the space.
    let both = format!("{before} {word}");
    line_break_boundaries(&both, shape::breaks()).any(|b| b == before.len() + 1)
}

#[cfg(test)]
mod tests {
    use dux_scene::{FontSpec, TextEngine};

    use super::super::{RuneText, shape::shape, tests::font_dir};
    use super::*;

    const TOKENS: &[&str] = &[
        "the",
        "office",
        "affluent",
        "AVATAR",
        "To",
        "Type",
        "We",
        "f",
        "fi",
        "naïve",
        "naï",
        "Straße",
        "coöperate",
        "(so",
        "it)",
        "\"quoted\"",
        "“curly”",
        "‘single’",
        "—",
        "–",
        "-",
        "x-ray",
        "self-made",
        "...",
        "…",
        "!",
        "?",
        "1",
        "23",
        "1/2",
        "3.14",
        "$5",
        "5%",
        "€20",
        "2x4",
        "x",
        "10:30",
        "a,b",
        "http://a.b/c?d=e&f",
        "/usr/bin",
        "[x]",
        "{y}",
        "<=",
        "->",
        "=>",
        "!=",
        "==",
        "||",
        "&&",
        "www",
        "0xff",
        "#fff",
        "@you",
        "it's",
        "don’t",
        "«ça",
        "va»",
        "c’est",
        "l'eau",
        "Łódź",
        "œuvre",
        "¿qué?",
        "½",
        "™",
        "·",
        "• item",
        "",
        "",
        "Ω",
        "%",
        ")",
        "(",
        "\"",
        "'",
        "a\u{301}",
        "\u{ad}soft",
        "tab\there",
        "日本",
        "→",
        "ﬁ",
        "123",
        "WAVE,",
        "word.",
        "word;",
        "A.",
        "V",
    ];
    const RUSSIAN: &[&str] = &["Привет", "мир", "это", "—", "текст,", "1", "«да»", "нет.", "Ёж", "УЛАН", "10%", "x"];
    const GREEK: &[&str] = &["Καλημέρα", "κόσμε", "—", "1", "«ναι»", "όχι.", "ΑΥΓΟ", "ΐ", ";", "·"];

    /// All that a shaped text says, as one that can be compared.
    fn told(s: &Shaped) -> impl PartialEq + std::fmt::Debug + use<> {
        let clusters: Vec<_> = (0..s.len())
            .map(|c| {
                let glyphs: Vec<_> = s.glyphs(c).map(|g| (g.id, g.x.to_bits(), g.y.to_bits())).collect();
                (s.byte(c), s.width(0..c), s.flags(c), glyphs)
            })
            .collect();
        let runs: Vec<_> = s
            .runs
            .iter()
            .map(|r| (r.clusters.clone(), Rc::as_ptr(&r.face).addr(), r.height, r.level, r.span))
            .collect();
        (clusters, s.width(0..s.len()), runs, s.paragraphs.clone(), (s.tabs, s.soft))
    }

    #[test]
    fn words_side_by_side_are_the_line() {
        let t = RuneText::new();
        let mut names = Vec::new();
        for f in std::fs::read_dir(font_dir()).unwrap().flat_map(|d| std::fs::read_dir(d.unwrap().path())).flatten() {
            let path = f.unwrap().path();
            if path.extension().is_some_and(|e| e == "ttf" || e == "otf") {
                names.extend(t.add_font_file(&path).unwrap());
            }
        }
        // Of others only what is there: another font would come in its place.
        let installed = t.fonts.borrow().families();
        names.extend(
            ["DejaVu Sans", "DejaVu Serif", "Cantarell", "Ubuntu", "Noto Sans", "Liberation Serif"]
                .map(String::from)
                .into_iter()
                .filter(|n| installed.contains(n)),
        );
        names.sort();
        names.dedup();
        let mut seed = 5u32;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        for (n, name) in names.iter().enumerate() {
            let mut font = FontSpec {
                families: vec![name.as_str().into()],
                pixel_size: [14.0, 13.5, 20.0][n % 3],
                ..Default::default()
            };
            let mut used = [None; 2];
            for round in 0..60 {
                if round == 45 {
                    let font = t.font(&font);
                    let words = font.words.borrow();
                    used = [Script::Latin, Script::Greek]
                        .map(|s| Some(words.iter().find(|w| w.script == s)?.all.iter().any(|w| !w.apart)));
                }
                if round == 30 {
                    font.weight = 700;
                    (font.letter_spacing, font.word_spacing) = (0.5, 3.0);
                } else if round == 45 {
                    font.features = vec![(*b"tnum", 1), (*b"kern", 0)];
                }
                let tokens = [TOKENS, &TOKENS[..60], &TOKENS[..60], RUSSIAN, GREEK][random(5)];
                let mut text = String::new();
                for _ in 0..random(60) + 10 {
                    text.push_str(tokens[random(tokens.len())]);
                    text.push_str([" ", " ", " ", " ", "  ", "\n"][random(6)]);
                }
                let shaped = |off| {
                    OFF.set(off);
                    let font = t.font(&font);
                    Rc::new(shape(&mut t.fonts.borrow_mut(), text.as_str().into(), &font, Spans::default()))
                };
                let whole = shaped(true);
                let words = shaped(false);
                let (words_told, whole_told) = (told(&words), told(&whole));
                if words_told != whole_told {
                    let (a, b) = (format!("{words_told:?}"), format!("{whole_told:?}"));
                    let at = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count().saturating_sub(120);
                    panic!(
                        "{name} {text:?}\nwords {}\nwhole {}",
                        &a[at..(at + 300).min(a.len())],
                        &b[at..(at + 300).min(b.len())]
                    );
                }
            }
            // Notable kerns with spaces.
            assert_eq!(used[0], Some(name != "Notable"), "{name}");
            if name.starts_with("FiraCode") {
                // Its Greek capitals look different beside one with a space before it.
                assert_eq!(used[1], Some(false), "{name}");
            }
        }
    }
}
