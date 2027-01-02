//! Against what Qt 6.12.1 lays out with the same fonts, recorded by `testdata/record.py`.
//!
//! The fonts are dux-qml-common's, looked for in `DUX_TEST_FONTS` (its `DCommon/assets/fonts`).

use std::path::PathBuf;

use super::*;
use dux_scene::{Affinity, Caps, Elide, HAlign, Hinting, PathEl, TextRender, TextStyleEffect, TextWrap};
use rune_paint::{KIND_GLYPH, KIND_RECT};

const ALL: &str = include_str!("testdata/qt-all.tsv");
const VAR: &str = include_str!("testdata/qt-var.tsv");
const STATIC: &str = include_str!("testdata/qt-static.tsv");
const LINES: &str = include_str!("testdata/qt-lines.tsv");
const MAC_ALL: &str = include_str!("testdata/mac-all.tsv");
const MAC_VAR: &str = include_str!("testdata/mac-var.tsv");
const MAC_STATIC: &str = include_str!("testdata/mac-static.tsv");
const MAC_LINES: &str = include_str!("testdata/mac-lines.tsv");
/// The system's font, and what stands in for others.
#[cfg(target_vendor = "apple")]
const MAC_SYSTEM: &str = include_str!("testdata/mac-system.tsv");
#[cfg(target_vendor = "apple")]
const MAC_PIXELS: &str = include_str!("testdata/mac-pixels.tsv");
/// With DejaVu Sans and Noto Color Emoji.
const INSTALLED: &str = include_str!("testdata/qt-installed.tsv");
/// Qt rounds a glyph's advance and its kerning apart, this engine rounds their sum: up to 1/64 px a pair.
const PER_GLYPH: f64 = 1.0 / 64.0;

pub(super) fn font_dir() -> PathBuf {
    let dir = std::env::var_os("DUX_TEST_FONTS").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("dux-rune/ref/dux-qml-common/DCommon/assets/fonts")
    });
    assert!(dir.is_dir(), "set DUX_TEST_FONTS to dux-qml-common's DCommon/assets/fonts");
    dir
}

/// An engine with the fonts and the rules `data` was recorded with, whatever this system's are.
fn engine(data: &str) -> RuneText {
    let rules = if data.lines().next().unwrap().contains("CoreText") { Rules::CoreText } else { Rules::FreeType };
    let (t, dir) = (RuneText::with_rules(rules), font_dir());
    if cfg!(target_vendor = "apple") && rules == Rules::FreeType {
        // CoreText would thicken what FreeType doesn't.
        t.set_smoothing(FontSmoothing::Off);
    }
    for (_, f) in rows(data, "F") {
        t.add_font_file(&dir.join(f[0])).unwrap();
    }
    t
}

fn rows<'a>(data: &'a str, kind: &'a str) -> impl Iterator<Item = (usize, Vec<&'a str>)> {
    data.lines().enumerate().filter_map(move |(i, l)| {
        let mut f = l.split('\t');
        (f.next() == Some(kind)).then(|| (i + 1, f.collect()))
    })
}

fn numbers(s: &str) -> Vec<f64> {
    s.split_ascii_whitespace().map(|n| n.parse().unwrap()).collect()
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\t", "\t")
}

fn tags<T: std::str::FromStr<Err: std::fmt::Debug>>(v: &str) -> Vec<([u8; 4], T)> {
    v.split(',')
        .map(|t| t.split_once('=').unwrap())
        .map(|(t, v)| (t.as_bytes().try_into().unwrap(), v.parse().unwrap()))
        .collect()
}

fn font(s: &str) -> FontSpec {
    let mut f = FontSpec::default();
    for (k, v) in s.split(';').map(|kv| kv.split_once(':').unwrap()) {
        match k {
            "family" => f.families = vec![v.into()],
            "size" => f.pixel_size = v.parse().unwrap(),
            "weight" => f.weight = v.parse().unwrap(),
            "italic" => f.italic = true,
            "ls" => f.letter_spacing = v.parse().unwrap(),
            "ws" => f.word_spacing = v.parse().unwrap(),
            "kern" => f.kerning = false,
            "feat" => f.features = tags(v),
            "axes" => f.axes = tags(v),
            "hint" => {
                f.hinting = [Hinting::None, Hinting::Vertical, Hinting::Full]
                    [["none", "vertical", "full"].iter().position(|h| *h == v).unwrap()]
            }
            "caps" => {
                f.caps = match v {
                    "AllUppercase" => Caps::AllUppercase,
                    "AllLowercase" => Caps::AllLowercase,
                    "SmallCaps" => Caps::SmallCaps,
                    "Capitalize" => Caps::Capitalize,
                    _ => panic!("{v}"),
                }
            }
            _ => panic!("{k}"),
        }
    }
    f
}

fn request(spec: &str, options: &str, text: &str) -> TextRequest {
    let mut r = TextRequest::new(unescape(text), font(spec));
    for (k, v) in options.split(';').filter_map(|kv| kv.split_once(':')) {
        match k {
            "width" => r.width = Some(v.parse().unwrap()),
            "height" => r.height = Some(v.parse().unwrap()),
            "elide" => {
                r.elide = match v {
                    "None" => Elide::None,
                    "Left" => Elide::Left,
                    "Middle" => Elide::Middle,
                    "Right" => Elide::Right,
                    _ => panic!("{v}"),
                }
            }
            "align" => {
                r.align = match v {
                    "Left" => HAlign::Left,
                    "Right" => HAlign::Right,
                    "HCenter" => HAlign::Center,
                    "Justify" => HAlign::Justify,
                    _ => panic!("{v}"),
                }
            }
            "wrap" => {
                r.wrap = match v {
                    "NoWrap" => TextWrap::None,
                    "WordWrap" => TextWrap::Word,
                    "WrapAnywhere" => TextWrap::Anywhere,
                    "Wrap" => TextWrap::WordOrAnywhere,
                    _ => panic!("{v}"),
                }
            }
            "lh" => r.line_height = LineHeight::Proportional(v.parse().unwrap()),
            "fixed" => r.line_height = LineHeight::Fixed(v.parse().unwrap()),
            "max" => r.max_lines = Some(v.parse().unwrap()),
            _ => panic!("{k}"),
        }
    }
    r
}

/// `spans` are `from-to/font`, with what differs from `spec`.
fn styled(spec: &str, options: &str, text: &str, spans: &str) -> TextRequest {
    let mut r = request(spec, options, text);
    for s in spans.split('|').filter(|s| !s.is_empty()) {
        let (range, own) = s.split_once('/').unwrap();
        let (from, to) = range.split_once('-').unwrap();
        r.spans.push(span(from.parse().unwrap()..to.parse().unwrap(), font(&format!("{spec};{own}"))));
    }
    r
}

fn span(range: std::ops::Range<usize>, font: FontSpec) -> TextSpan {
    TextSpan { range, font, color: None, background: None, link: None, rise: 0.0, object: None }
}

struct Report(Vec<String>, usize);

impl Report {
    fn done(self, what: &str) {
        assert!(self.1 > 0, "no {what} recorded");
        assert!(self.0.is_empty(), "{} of {} {what} differ from Qt:\n{}", self.0.len(), self.1, self.0.join("\n"));
    }
}

/// Compares the recorded texts `keep` takes.
fn compare(sets: &[&str], what: &str, keep: impl Fn(&str, &str, &str) -> bool) {
    let mut report = Report(Vec::new(), 0);
    for &data in sets {
        let t = engine(data);
        for (line, f) in rows(data, "T") {
            if !keep(f[0], f[1], f[2]) {
                continue;
            }
            report.1 += 1;
            let (qt, lines) = (numbers(f[3]), numbers(f[4]));
            let l = t.layout(&request(f[0], f[1], f[2]));
            // Qt shapes with the kerning of the font's default instance, this engine with that of the axes.
            let kerning = if f[0].contains("axes") { 0.7 } else { 0.0 };
            let slack = slack(f[2]) + kerning;
            let mut off = Vec::new();
            let mut check = |name: &str, got: f64, want: f64, slack: f64| {
                if (got - want).abs() > slack {
                    off.push(format!("{name} {got} not {want}"));
                }
            };
            check("implicitWidth", l.natural_width(), qt[0], slack);
            check("implicitHeight", l.lines().last().unwrap().rect.bottom(), qt[1], 1e-4);
            check("contentWidth", l.size().w, qt[2], slack);
            check("contentHeight", l.size().h, qt[3], 1e-4);
            check("baseline", l.lines()[0].baseline, qt[4], 1e-4);
            check("lines", l.lines().len() as f64, qt[5], 0.0);
            if l.lines().len() == lines.len() / 2 {
                let first = l.lines()[0].baseline;
                for (i, (got, want)) in l.lines().iter().zip(lines.chunks(2)).enumerate() {
                    // Recorded with the handler that moves lines by the line height, rounding on the way.
                    check(&format!("line {i} y"), got.baseline - first, want[0] - lines[0], PER_GLYPH + 1e-4);
                    check(&format!("line {i} width"), got.rect.w, want[1], slack);
                }
            }
            if !off.is_empty() {
                let rules = t.fonts.borrow().rules;
                report.0.push(format!("{rules:?} {line}: {} {} {:?}: {}", f[0], f[1], f[2], off.join(", ")));
            }
        }
    }
    report.done(what);
}

/// Rounding of the glyphs' advances over a text, which adds up.
fn slack(text: &str) -> f64 {
    PER_GLYPH * unescape(text).chars().count() as f64 / 2.0 + 0.001
}

/// Sizes and what is cut off, with the options that limit a text.
fn compare_cut(sets: &[&str], keep: impl Fn(&str, &str) -> bool) {
    let mut report = Report(Vec::new(), 0);
    for &data in sets {
        let t = engine(data);
        for (line, f) in rows(data, "E").filter(|(_, f)| keep(f[1], f[2])) {
            report.1 += 1;
            let qt = numbers(f[4]);
            let l = t.layout(&styled(f[0], f[1], f[2], f[3]));
            // `Text` leaves the empty line after a last newline out of its count and content, but not its implicit height.
            let lines = l.lines();
            let last = lines.last().unwrap();
            let empty = lines.len() > 1 && f[2].ends_with("\\n") && last.range.is_empty() && !l.truncated();
            let (count, height) =
                if empty { (lines.len() - 1, l.size().h - last.rect.h) } else { (lines.len(), l.size().h) };
            let slack = slack(f[2]);
            let mut got = vec![
                ("implicitWidth", l.natural_width(), qt[0], slack),
                ("contentWidth", l.size().w, qt[2], slack),
                ("contentHeight", height, qt[3], 1e-4),
                ("baseline", lines[0].baseline, qt[4], 1e-4),
                ("lines", count as f64, qt[5], 0.0),
                ("truncated", f64::from(u8::from(l.truncated())), qt[6], 0.0),
            ];
            if !f[1].contains("height") {
                got.push(("implicitHeight", l.size().h, qt[1], 1e-4));
            }
            let off: Vec<_> = got
                .iter()
                .filter(|(_, g, w, s)| (g - w).abs() > *s)
                .map(|(n, g, w, _)| format!("{n} {g} not {w}"))
                .collect();
            if !off.is_empty() {
                report.0.push(format!("{line}: {} {} {:?} {}: {}", f[0], f[1], f[2], f[3], off.join(", ")));
            }
        }
    }
    report.done("cut texts");
}

/// Carets, and the positions points hit.
fn compare_carets(sets: &[&str]) {
    let mut report = Report(Vec::new(), 0);
    for &data in sets {
        let t = engine(data);
        for (line, f) in rows(data, "C") {
            report.1 += 1;
            let (qt, carets, hits) = (numbers(f[4]), numbers(f[5]), numbers(f[6]));
            let l = t.layout(&styled(f[0], f[1], f[2], f[3]));
            let slack = slack(f[2]);
            let mut off = Vec::new();
            // `TextEdit` doesn't count what justifying adds to a line, and starts lines wider than itself at its left.
            let width = if f[1].contains("Justify") { qt[0] } else { l.size().w };
            // Where a line ends at a change of fonts, Qt adds the overhang of another glyph.
            let slack_w = if f[3].is_empty() { slack } else { 1.0 + slack };
            let shift = |y: f64| l.lines().iter().find(|l| l.rect.bottom() > y).map_or(0.0, |l| l.rect.x.min(0.0));
            for (name, got, want, slack) in [
                ("width", width, qt[0], slack_w),
                ("height", l.size().h, qt[1], 1e-4),
                ("baseline", l.lines()[0].baseline, qt[2], 1e-4),
            ] {
                if (got - want).abs() > slack {
                    off.push(format!("{name} {got} not {want}"));
                }
            }
            let text = unescape(f[2]);
            let whole: Vec<usize> = rune_unicode::grapheme_boundaries(&text).collect();
            // Rune puts the characters that set a direction on another side of the text they turn.
            let turned = |s: &str| s.starts_with(['\u{202c}', '\u{202e}', '\u{200f}']);
            let right_to_left = l.lines()[0].right_to_left;
            // Qt leaves room for the space a justified line breaks at if it reads right to left: here it ends flush. And
            // after text of the other direction Qt has room for that space in its carets, but not where it draws.
            let justified = right_to_left && f[1].contains("Justify");
            let wrapped = l.lines().len() > 1 && l.lines()[0].range.end < text.lines().next().unwrap_or("").len();
            let mixed = !text.is_ascii() && wrapped;
            let turned_before = |s: &str| s.ends_with('\u{202c}');
            for c in carets.chunks(4) {
                let at = c[0] as usize;
                if !(whole.contains(&at) || at == text.len())
                    || turned(&text[at..])
                    || turned_before(&text[..at])
                    || justified
                    || mixed && (!right_to_left || text.contains('\u{202e}'))
                {
                    continue;
                }
                let mut r = l.caret(c[0] as usize, Affinity::After);
                r.x -= shift(r.y);
                if (r.x - c[1]).abs() > slack || (r.y - c[2]).abs() > 1e-4 || (r.h - c[3]).abs() > 1e-4 {
                    off.push(format!("caret {} at {},{} {} not {},{} {}", c[0], r.x, r.y, r.h, c[1], c[2], c[3]));
                }
            }
            for h in hits.chunks(3) {
                // Qt's hits in lines that wrap and read right to left are off by the space they break at, against its own
                // carets.
                let skip = mixed || text.contains('\u{202e}');
                if skip {
                    break;
                }
                let at = |x: f64| l.hit(Point::new(x + shift(h[1]), h[1])).0 as f64;
                // Rounding moves the edges between characters.
                let hits = [0.0, -slack - 0.02, slack + 0.02].map(|d| at(h[0] + d));
                let (a, b) = (hits[0].min(h[2]) as usize, hits[0].max(h[2]) as usize);
                // Qt turns a space beside a change of direction now this way, now that.
                if !hits.contains(&h[2]) && !(right_to_left && &text[a..b] == " ") {
                    off.push(format!("hit {},{} is {} not {}", h[0], h[1], at(h[0]), h[2]));
                }
            }
            if !off.is_empty() {
                report.0.push(format!("{line}: {} {} {:?} {}: {}", f[0], f[1], f[2], f[3], off.join(", ")));
            }
        }
    }
    report.done("carets");
}

/// Whole pixels, as Qt's software renderer grows a box to them, which these were recorded with.
fn outward(r: Rect) -> [f64; 4] {
    let (x0, y0) = ((r.x + 1e-3).floor(), (r.y + 1e-3).floor());
    [x0, y0, (r.right() - 1e-3).ceil() - x0, (r.bottom() - 1e-3).ceil() - y0]
}

fn compare_selections(sets: &[&str]) {
    let mut report = Report(Vec::new(), 0);
    for &data in sets {
        let t = engine(data);
        for (line, f) in rows(data, "S") {
            report.1 += 1;
            let l = t.layout(&request(f[0], f[1], f[2]));
            let mut got: Vec<[f64; 4]> =
                l.range_rects(f[3].parse().unwrap()..f[4].parse().unwrap()).into_iter().map(outward).collect();
            got.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
            got.dedup_by(|b, a| {
                let meet = a[1] == b[1] && a[0] + a[2] >= b[0];
                if meet {
                    a[2] = b[0] + b[2] - a[0];
                }
                meet
            });
            got.dedup_by(|b, a| {
                let meet = a[0] == b[0] && a[2] == b[2] && a[1] + a[3] == b[1];
                if meet {
                    a[3] += b[3];
                }
                meet
            });
            let want: Vec<[f64; 4]> = numbers(f[5]).chunks(4).map(|b| [b[0], b[1], b[2], b[3]]).collect();
            if got != want {
                report.0.push(format!("{line}: {} {} {:?} {}..{}: {got:?} not {want:?}", f[0], f[1], f[2], f[3], f[4]));
            }
        }
    }
    report.done("selections");
}

#[test]
fn eliding() {
    compare_cut(&[LINES, MAC_LINES], |o, _| o.contains("elide") && !o.contains("wrap"));
}

#[test]
fn limited_lines() {
    compare_cut(&[LINES, MAC_LINES], |o, _| !o.contains("elide") || o.contains("wrap"));
}

#[test]
fn carets_and_hits() {
    compare_carets(&[LINES, MAC_LINES]);
}

/// Where Qt doesn't: in lines that wrap and read right to left. Between two directions one position has two places.
#[test]
fn hits_agree_with_carets() {
    let t = engine(ALL);
    let texts = ["\u{200f}\u{202e}abc def ghi jkl\u{202c}", "abc def ghi", "a  b\tc"];
    for text in texts {
        for align in [HAlign::Start, HAlign::Center, HAlign::Justify] {
            let mut r = TextRequest::new(text, font(FLEX));
            (r.width, r.wrap, r.align) = (Some(75.0), TextWrap::WordOrAnywhere, align);
            let l = t.layout(&r);
            for line in l.lines() {
                for x in 0..75 {
                    let x = f64::from(x);
                    let (pos, side) = l.hit(Point::new(x, line.rect.y + 3.0));
                    let c = l.caret(pos, side);
                    assert_eq!(c.y, line.rect.y, "{text:?} {align:?} {x}: {pos} {side:?}");
                    // No character is wider than this, but for the spaces of a justified line.
                    let wide = if align == HAlign::Justify { 45.0 } else { 12.0 };
                    let near = (c.x - x).abs() < wide || x < line.rect.x || x > line.rect.right() - 5.0;
                    assert!(near, "{text:?} {align:?} {x}: {pos} {side:?} is at {}", c.x);
                }
            }
        }
    }
}

#[test]
fn selections() {
    compare_selections(&[LINES, MAC_LINES]);
}

#[test]
fn underlines() {
    let mut report = Report(Vec::new(), 0);
    for data in [LINES, MAC_LINES] {
        let t = engine(data);
        for (line, f) in rows(data, "U") {
            report.1 += 1;
            let mut r = request(f[0], f[1], f[2]);
            r.font.underline = true;
            let mut got = Vec::new();
            emit::decorations(&Of::layout(&t.layout(&r)), 0..usize::MAX, |r, _| got.extend(outward(r)));
            if got != numbers(f[3]) {
                report.0.push(format!("{line}: {} {} {:?}: {got:?} not {}", f[0], f[1], f[2], f[3]));
            }
        }
    }
    report.done("underlines");
}

#[test]
fn alignment() {
    let mut report = Report(Vec::new(), 0);
    for data in [LINES, MAC_LINES] {
        let t = engine(data);
        for (line, f) in rows(data, "I") {
            report.1 += 1;
            let c = cmd(&t, &request(f[0], f[1], f[2]));
            let all = emitted(&t, &c, 100.0, 0.0, 1.0);
            let mut got = Vec::new();
            for l in c.layout.lines() {
                let on_line: Vec<Instance> = all
                    .iter()
                    .filter(|i| (l.rect.y..l.rect.bottom()).contains(&f64::from(i.rect[1] + i.rect[3] / 2.0)))
                    .cloned()
                    .collect();
                let b = drawn(&t, &on_line);
                got.extend([f64::from(b[0]) - 100.0, f64::from(b[2]) - 100.0]);
            }
            let want = numbers(f[3]);
            // The rasterizers differ in how dark an edge is.
            if got.len() != want.len() || got.iter().zip(&want).any(|(g, w)| (g - w).abs() > 1.0) {
                report.0.push(format!("{line}: {} {} {:?}: {got:?} not {want:?}", f[0], f[1], f[2]));
            }
        }
    }
    report.done("alignments");
}

const GREEN: Color = Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };

/// `text` with a span over each part between `[` and `]`, changed by `f`, which gets its index.
fn marked(spec: &str, text: &str, f: impl Fn(usize, &mut TextSpan)) -> TextRequest {
    let mut r = TextRequest::new("", font(spec));
    let mut plain = String::new();
    for (i, part) in text.split(['[', ']']).enumerate() {
        let from = plain.len();
        plain.push_str(part);
        if i % 2 == 1 {
            let mut s = span(from..plain.len(), r.font.clone());
            f(i / 2, &mut s);
            r.spans.push(s);
        }
    }
    r.text = plain.into();
    r
}

#[test]
fn span_backgrounds() {
    let t = engine(ALL);
    let boxes = |r: &TextRequest| -> Vec<[f64; 4]> {
        Of::layout(&t.layout(r)).backgrounds(0..t.layout(r).lines().len()).iter().map(|(b, _)| outward(*b)).collect()
    };
    // Read off grabs of Qt's window.
    let green = |s: &mut TextSpan| s.background = Some(GREEN);
    assert_eq!(boxes(&marked(FLEX, "ab [cd] ef", |_, s| green(s))), [[27.0, 0.0, 24.0, 26.0]]);
    let beside = marked(FLEX, "ab [X] [cd] ef", |i, s| if i == 0 { s.font.pixel_size = 40.0 } else { green(s) });
    assert_eq!(boxes(&beside), [[57.0, 0.0, 24.0, 51.0]]);
    let small = marked(FLEX, "ab [cd] ef", |_, s| {
        s.font.pixel_size = 10.0;
        green(s);
    });
    assert_eq!(boxes(&small), [[27.0, 0.0, 12.0, 26.0]]);
    let mut wrapped = marked(FLEX, "[the quick brown fox]", |_, s| green(s));
    (wrapped.width, wrapped.wrap) = (Some(80.0), TextWrap::WordOrAnywhere);
    assert_eq!(
        boxes(&wrapped),
        [[0.0, 0.0, 30.0, 26.0], [0.0, 26.0, 49.0, 26.0], [0.0, 52.0, 58.0, 26.0], [0.0, 78.0, 28.0, 26.0]]
    );

    let c = cmd(&t, &marked(FLEX, "ab [cd] ef", |_, s| green(s)));
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    assert_eq!((all[0].params[1], all[0].fill), (KIND_RECT, [0.0, 1.0, 0.0, 1.0]), "behind the text");
    assert_eq!(t.outline_path(&c)[0].1, GREEN);
}

#[test]
fn lines_of_mixed_sizes() {
    let t = engine(ALL);
    let boxes = |set: fn(&mut FontSpec)| {
        let mut r = marked(FLEX, "[ ][ ][ ]", |i, s| {
            set(&mut s.font);
            s.font.pixel_size = if i == 1 { 40.0 } else { 20.0 };
        });
        r.font = font(FLEX);
        let mut out = Vec::new();
        emit::decorations(&Of::layout(&t.layout(&r)), 0..usize::MAX, |r, _| out.push(outward(r)));
        out
    };
    // Read off grabs of Qt's window: one underline, that of the largest font, and the others by font.
    assert_eq!(boxes(|f| f.underline = true), [[0.0, 45.0, 18.0, 4.0]]);
    assert_eq!(boxes(|f| f.strikeout = true), [[4.0, 26.0, 10.0, 4.0], [0.0, 32.0, 5.0, 2.0], [13.0, 32.0, 5.0, 2.0]]);
    assert_eq!(boxes(|f| f.overline = true), [[4.0, 0.0, 10.0, 4.0], [0.0, 19.0, 5.0, 2.0], [13.0, 19.0, 5.0, 2.0]]);
}

#[test]
fn span_colours_and_rise() {
    let t = engine(ALL);
    let r = marked(FLEX, "H[I]H[I]", |i, s| if i == 0 { s.color = Some(RED) } else { s.rise = 7.0 });
    let mut c = cmd(&t, &r);
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    let red: Vec<f32> = all.iter().map(|i| i.fill[0]).collect();
    assert_eq!(red, [0.0, 1.0, 0.0, 0.0]);
    assert_eq!(all[3].rect[1], all[1].rect[1] - 7.0, "up");
    assert_eq!(c.layout.size().h, 26.0, "a rise doesn't make the line higher");
    let paths = t.outline_path(&c);
    assert_eq!(paths.iter().map(|p| p.1).collect::<Vec<_>>(), [BLACK, RED]);
    c.selection = Some((0..2, GREEN, BLACK));
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    let glyphs: Vec<_> = glyphs(&all).iter().map(|i| i.fill[..2].to_vec()).collect();
    assert_eq!(glyphs, [[0.0, 1.0], [0.0, 1.0], [0.0, 0.0], [0.0, 0.0]], "the selection's colour wins");
}

#[test]
fn links() {
    let t = engine(ALL);
    let mut r = marked(FLEX, "go to [this place] or [that]", |i, s| s.link = Some(["a", "b"][i].into()));
    let l = t.layout(&r);
    let at = |l: &Rc<dyn TextLayout>, pos: usize, dx: f64| {
        let c = l.caret(pos, Affinity::After);
        l.link_at(Point::new(c.x + dx, c.y + 5.0)).map(|s| s.to_string())
    };
    assert_eq!(at(&l, 6, -1.0), None);
    assert_eq!(at(&l, 6, 1.0).as_deref(), Some("a"));
    assert_eq!(at(&l, 16, -1.0).as_deref(), Some("a"));
    assert_eq!(at(&l, 16, 1.0), None);
    assert_eq!(at(&l, 20, 1.0).as_deref(), Some("b"));
    assert_eq!(l.link_at(Point::new(60.0, -1.0)), None);
    assert_eq!(l.link_at(Point::new(60.0, 27.0)), None);
    // Also on lines after a break and in a text cut short.
    (r.width, r.wrap) = (Some(70.0), TextWrap::Word);
    let l = t.layout(&r);
    assert!(l.lines().len() > 2);
    assert_eq!(at(&l, 12, 1.0).as_deref(), Some("a"));
    (r.width, r.wrap, r.elide) = (Some(100.0), TextWrap::None, Elide::Middle);
    let l = t.layout(&r);
    assert_eq!(at(&l, 1, 1.0), None);
    assert_eq!(l.link_at(Point::new(l.size().w - 3.0, 5.0)).as_deref(), Some("b"));
}

#[test]
fn objects_in_a_line() {
    let t = engine(ALL);
    let with = |size: Size, rise: f32| {
        marked("family:Google Sans Flex;size:13", "ab [\u{fffc}] cd", |_, s| (s.object, s.rise) = (Some(size), rise))
    };
    // As Qt's inline images: they stand on the baseline.
    let l = t.layout(&with(Size::new(20.0, 20.0), 0.0));
    assert_eq!((l.size().h, l.lines()[0].baseline), (24.0, 20.0));
    let x = l.caret(3, Affinity::After).x;
    assert_eq!(l.objects(), [(0, Rect::new(x, 0.0, 20.0, 20.0))]);
    assert_eq!(l.caret(6, Affinity::After).x, x + 20.0);
    let l = t.layout(&with(Size::new(8.0, 8.0), 0.0));
    assert_eq!((l.size().h, l.objects()[0].1.y.round()), (17.0, 5.0));
    let l = t.layout(&with(Size::new(20.0, 20.0), -5.0));
    assert_eq!((l.lines()[0].baseline, l.objects()[0].1.bottom()), (15.0, 20.0), "sunk");
    let c = cmd(&t, &with(Size::new(20.0, 20.0), 0.0));
    assert_eq!(emitted(&t, &c, 0.0, 0.0, 1.0).len(), 4, "the letters only");

    let mut r = with(Size::new(20.0, 20.0), 0.0);
    (r.width, r.wrap) = (Some(30.0), TextWrap::Word);
    let l = t.layout(&r);
    assert_eq!((l.lines().len(), l.objects()[0].1.x), (3, 0.0), "wraps like a word");
    (r.width, r.wrap, r.elide) = (Some(30.0), TextWrap::None, Elide::Right);
    assert!(t.layout(&r).objects().is_empty(), "cut off");
    r.elide = Elide::Left;
    r.width = Some(50.0);
    let l = t.layout(&r);
    assert!(l.truncated() && l.objects().len() == 1);
}

#[test]
fn positions_in_elided_text() {
    let t = engine(ALL);
    let text = "The quick brown fox jumps over the lazy dog";
    let mut r = TextRequest::new(text, font(FLEX));
    (r.width, r.elide) = (Some(150.0), Elide::Middle);
    let l = t.layout(&r);
    assert_eq!(l.lines()[0].range, 0..text.len());
    // Its ends are those of the text, and what is cut out is all where the ellipsis is.
    assert_eq!(l.hit(Point::new(1.0, 5.0)).0, 0);
    assert_eq!(l.hit(Point::new(149.0, 5.0)).0, text.len());
    assert_eq!(l.caret(0, Affinity::After).x, 0.0);
    let middle = l.caret(20, Affinity::After).x;
    assert_eq!(middle, l.caret(22, Affinity::After).x);
    let hidden = l.range_rects(18..24);
    assert_eq!((hidden.len(), hidden[0].x), (1, middle), "the ellipsis");
    assert_eq!(l.range_rects(0..text.len()).len(), 1);
    // Colours stay with their letters.
    r.spans = vec![span(40..43, r.font.clone())];
    r.spans[0].color = Some(RED);
    let all = emitted(&t, &cmd(&t, &r), 0.0, 0.0, 1.0);
    let red: Vec<bool> = all.iter().map(|i| i.fill[0] == 1.0).collect();
    assert_eq!(red.iter().filter(|r| **r).count(), 3);
    assert!(red.ends_with(&[true; 3]));

    (r.width, r.wrap, r.max_lines, r.elide) = (Some(100.0), TextWrap::Word, Some(2), Elide::Right);
    let l = t.layout(&r);
    assert_eq!((l.lines().len(), l.lines()[1].range.clone()), (2, l.lines()[0].range.end..text.len()));
    let (pos, _) = l.hit(Point::new(30.0, 30.0));
    let c = l.caret(pos, Affinity::After);
    assert!(l.lines()[1].range.contains(&pos) && c.y == 26.0 && (c.x - 30.0).abs() < 8.0);
}

#[test]
fn wrong_spans_are_an_error() {
    let t = engine(ALL);
    for ranges in [&[(2, 1)][..], &[(0, 9)], &[(0, 2), (1, 3)], &[(0, 5)]] {
        let mut r = TextRequest::new("abc\u{e9}", font(FLEX));
        r.spans = ranges.iter().map(|(from, to)| span(*from..*to, font(FLEX))).collect();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.layout(&r)));
        assert_eq!(result.is_err(), r.spans != [span(0..5, font(FLEX))]);
    }
}

/// A face without a bold gets one, in the atlas and in outlines alike.
#[test]
fn synthetic_bold_outlines() {
    let t = engine(ALL);
    // As it is on Linux, where Rune thickens as the outlines are, and doesn't stroke.
    t.set_smoothing(FontSmoothing::WindfoilChromium);
    for (family, text) in [("Notable", "Bog"), ("DM Serif Display", "a8&"), ("Gochi Hand", "Bog")] {
        let spec = format!("family:{family};size:60");
        // On a whole pixel, where a mask is drawn as it is.
        let on_pixel = |mut c: TextCmd| {
            let y = c.layout.lines()[0].baseline;
            c.origin.y = y.ceil() - y;
            c
        };
        let bold = on_pixel(plain(&t, &format!("{spec};weight:700"), text));
        let regular = on_pixel(plain(&t, &spec, text));
        let filled = |c: &TextCmd| {
            let commands: Vec<rune_svg::Command> = t.outline_path(c)[0].0.0.iter().map(svg).collect();
            let (mask, at) = rune_svg::Mask::new(&commands[..]).render();
            let mut on = std::collections::HashSet::new();
            for (i, _) in mask.iter().enumerate().filter(|(_, c)| **c >= 128) {
                on.insert((at.left + (i as u32 % at.width) as i32, at.top + (i as u32 / at.width) as i32));
            }
            on
        };
        let mut seen = std::collections::HashSet::new();
        for i in glyphs(&emitted(&t, &bold, 0.0, 0.0, 1.0)) {
            let w = i.rect[2] as usize;
            for (n, _) in mask(&t, i).iter().enumerate().filter(|(_, c)| **c >= 128) {
                seen.insert((i.rect[0] as i32 + (n % w) as i32, i.rect[1] as i32 + (n / w) as i32));
            }
        }
        let (b, ink) = (box_of(&t.outline_path(&bold)[0].0), bold.layout.ink());
        let near = |a: f64, b: f64| (a - b).abs() < 0.3;
        assert!(near(b.x, ink.x) && near(b.right(), ink.right()) && near(b.h, ink.h), "{family}: {b:?} {ink:?}");
        let outline = filled(&bold);
        let differ = outline.symmetric_difference(&seen).count();
        let more = outline.len() - filled(&regular).len();
        assert!(more * 20 > outline.len(), "{family} grows: {more} of {}", outline.len());
        assert!(differ * 25 < outline.len(), "{family}: {differ} of {} pixels differ from the atlas", outline.len());
    }
}

fn svg(e: &PathEl) -> rune_svg::Command {
    use rune_svg::Command as C;
    let p = |p: Point| rune_svg::Point::new(p.x as f32, p.y as f32);
    match *e {
        PathEl::Move(a) => C::MoveTo(p(a)),
        PathEl::Line(a) => C::LineTo(p(a)),
        PathEl::Quad(a, b) => C::QuadTo(p(a), p(b)),
        PathEl::Cubic(a, b, c) => C::CurveTo(p(a), p(b), p(c)),
        PathEl::Close => C::Close,
    }
}

#[test]
#[ignore = "needs DejaVu Sans and Noto Color Emoji in /usr/share/fonts"]
fn other_scripts_and_emoji() {
    compare(&[INSTALLED], "emoji", |_, _, _| true);
    compare_cut(&[INSTALLED], |_, _| true);
    compare_carets(&[INSTALLED]);
    compare_selections(&[INSTALLED]);
}

/// Whatever font has them: without one, a box stands for each letter.
#[test]
fn joined_scripts_are_spaced() {
    let t = engine(ALL);
    let width = |text: &str, spacing| {
        let mut font = font("family:Google Sans Flex;size:20");
        font.letter_spacing = spacing;
        t.layout(&TextRequest::new(text, font)).size().w
    };
    for (text, clusters) in [("سلم", 3.0), ("سلم 12", 6.0), ("ab سلم", 6.0), ("ܫܠܡ", 3.0)] {
        assert_eq!(width(text, 10.0) - width(text, 0.0), 10.0 * clusters, "{text}");
    }
}

/// What the installed fonts draw, which Qt and this engine choose apart.
const FALLBACK: [&str; 7] = ["日本語", "😀", "→", "abc 日本", "שלום", "مرحبا", "hi 😀"];

fn wrapped(options: &str) -> bool {
    options.contains("width")
}

#[test]
fn families_have_qts_names() {
    for (rules, data) in [(Rules::FreeType, ALL), (Rules::CoreText, MAC_ALL)] {
        let (t, dir) = (RuneText::with_rules(rules), font_dir());
        for (_, f) in rows(data, "F") {
            let names = t.add_font_file(&dir.join(f[0])).unwrap();
            assert_eq!(names.join("|"), f[1], "{}", f[0]);
        }
    }
}

#[test]
fn font_metrics() {
    let mut report = Report(Vec::new(), 0);
    let sets = [
        ALL,
        MAC_ALL,
        #[cfg(target_vendor = "apple")]
        MAC_SYSTEM,
    ];
    for data in sets {
        let t = engine(data);
        for (line, f) in rows(data, "M") {
            report.1 += 1;
            let m = t.metrics(&font(f[0]));
            let got = [
                m.ascent,
                m.descent,
                m.leading,
                m.height,
                m.line_spacing,
                m.x_height,
                m.cap_height,
                m.average_char_width,
                m.max_char_width,
                m.min_left_bearing,
                m.min_right_bearing,
                m.underline_position,
                m.overline_position,
                m.strikeout_position,
                m.line_width,
            ];
            let want = numbers(f[3]);
            // Without an underline of its own, the icons' font gets CoreText's, which nothing draws.
            let made_up = |i: usize| f[0].contains("Symbols") && data == MAC_ALL && [11, 14].contains(&i);
            // Qt leaves the interface font's variations of the line's width unrounded.
            let slack = |i: usize| if f[0].contains(".Apple") && [11, 14].contains(&i) { PER_GLYPH } else { 0.0 };
            let off: Vec<_> = (got.iter().zip(&want).enumerate())
                .filter(|(i, (g, w))| (*g - *w).abs() > 0.001 + slack(*i) && !made_up(*i))
                .collect();
            if !off.is_empty() {
                report.0.push(format!("{line}: {} {off:?}", f[0]));
            }
        }
    }
    report.done("metrics");
}

#[test]
fn one_line() {
    compare(&[ALL, MAC_ALL], "texts", |f, o, t| {
        !wrapped(o)
            && !f.contains("italic")
            && !f.contains("Symbols")
            && !FALLBACK.contains(&t)
            && !t.ends_with("\\n")
            && !f.contains("weight")
            && !f.contains("axes")
    });
}

#[test]
fn icons() {
    compare(&[ALL, MAC_ALL], "icons", |f, _, _| f.contains("Symbols"));
}

#[test]
fn wrapping() {
    compare(&[ALL, MAC_ALL], "wrapped texts", |_, o, t| wrapped(o) && !t.contains('本'));
}

#[test]
fn weights_and_axes() {
    let plain = |f: &str, _: &str, _: &str| {
        (f.contains("italic") || f.contains("weight") || f.contains("axes")) && !f.contains("Symbols")
    };
    compare(&[ALL, MAC_ALL], "weights", plain);
    compare(&[STATIC, MAC_STATIC], "static weights", move |f, o, t| plain(f, o, t) && f.contains("weight"));
    compare(&[VAR, MAC_VAR], "axes", |f, _, _| f.contains("axes") || f.ends_with("weight:400"));
}

#[test]
fn synthetic_bold_widths() {
    compare(&[LINES, MAC_LINES], "bold texts", |_, _, _| true);
}

#[test]
fn advances() {
    let mut report = Report(Vec::new(), 0);
    for (all, lines) in [(ALL, LINES), (MAC_ALL, MAC_LINES)] {
        let t = engine(all);
        for (line, f) in rows(all, "A").chain(rows(lines, "A")) {
            report.1 += 1;
            let text = unescape(f[2]);
            let (got, want) = (t.advance(&text, &font(f[0])), numbers(f[3])[0]);
            if (got - want).abs() > slack(f[2]) {
                report.0.push(format!("{line}: {} {text:?} {got} not {want}", f[0]));
            }
        }
    }
    report.done("advances");
}

const CLIP: [f32; 4] = [0.0, 0.0, 1000.0, 1000.0];
const BLACK: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
const RED: Color = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const FLEX: &str = "family:Google Sans Flex;size:20";
const ICONS: &str = "family:DCommon Material Symbols Rounded;size:24";

fn cmd(t: &RuneText, request: &TextRequest) -> TextCmd {
    TextCmd {
        layout: t.layout(request),
        origin: Point::new(0.0, 0.0),
        color: BLACK,
        style: TextStyleEffect::Normal,
        render: TextRender::Qt,
        selection: None,
    }
}

fn plain(t: &RuneText, spec: &str, text: &str) -> TextCmd {
    cmd(t, &TextRequest::new(text, font(spec)))
}

fn emitted(t: &RuneText, c: &TextCmd, x: f64, y: f64, scale: f64) -> Vec<Instance> {
    let mut out = Vec::new();
    assert!(t.emit(c, Affine([scale, 0.0, 0.0, scale, x * scale, y * scale]), CLIP, 1.0, &mut out));
    out
}

fn of_kind(all: &[Instance], kind: f32) -> Vec<&Instance> {
    all.iter().filter(|i| i.params[1] == kind).collect()
}

fn glyphs(all: &[Instance]) -> Vec<&Instance> {
    all.iter().filter(|i| [KIND_GLYPH, KIND_FRINGED].contains(&i.params[1])).collect()
}

/// The coverage `i` samples, row by row. Green's, where each channel has its own.
fn mask(t: &RuneText, i: &Instance) -> Vec<u8> {
    if i.params[1] == KIND_FRINGED {
        return t.fringes().green((i.uv[0] as u32, i.uv[1] as u32));
    }
    let atlas = &mut t.painter.borrow_mut().atlas;
    fills::fill(atlas);
    let page = atlas.page_data(i.params[2] as usize).unwrap();
    let side = rune_text::ATLAS_SIZE as usize;
    let [x, y, w, h] = [i.uv[0], i.uv[1], i.rect[2], i.rect[3]].map(|v| v as usize);
    (y..y + h).flat_map(|r| page[r * side + x..r * side + x + w].to_vec()).collect()
}

/// The box of the pixels at least half covered.
fn drawn(t: &RuneText, all: &[Instance]) -> [f32; 4] {
    covered(t, all, 128)
}

fn covered(t: &RuneText, all: &[Instance], least: u8) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for i in glyphs(all) {
        for (n, _) in mask(t, i).iter().enumerate().filter(|(_, c)| **c >= least) {
            let w = i.rect[2] as usize;
            let (x, y) = (i.rect[0] + (n % w) as f32, i.rect[1] + (n / w) as f32);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1.0), b[3].max(y + 1.0)];
        }
    }
    b
}

#[test]
#[cfg(target_vendor = "apple")]
fn the_systems_font() {
    let t = engine(MAC_SYSTEM);
    for (_, f) in rows(MAC_SYSTEM, "N").filter(|(_, f)| f[0] != "application") {
        assert_eq!(t.resolve_family(&font(f[0])), f[1], "{}", f[0]);
    }
    assert_eq!(
        t.metrics(&font("family:No Such Family;size:13")),
        t.metrics(&font("family:.AppleSystemUIFont;size:13"))
    );
    assert_eq!(t.resolve_family(&FontSpec::default()), ".AppleSystemUIFont");
    let mut report = Report(Vec::new(), 0);
    for (line, f) in rows(MAC_SYSTEM, "I") {
        report.1 += 1;
        let i = t.info(&font(f[0]));
        let got =
            [i.family, i.style, i.weight.to_string(), u8::from(i.bold).to_string(), u8::from(i.italic).to_string()];
        if got[..] != f[1..] {
            report.0.push(format!("{line}: {} {got:?} not {:?}", f[0], &f[1..]));
        }
    }
    report.done("faces");
    let mut report = Report(Vec::new(), 0);
    for (line, f) in rows(MAC_SYSTEM, "B") {
        report.1 += 1;
        let (r, qt) = (t.bounds(&unescape(f[1]), &font(f[0])).expect("CoreText's rules"), numbers(f[2]));
        if [r.x, r.y, r.w, r.h].iter().zip(&qt).any(|(a, b)| (a - b).abs() > 0.035) {
            report.0.push(format!("{line}: {} {:?} {r:?} not {qt:?}", f[0], f[1]));
        }
    }
    report.done("bounding boxes");
    compare(&[MAC_SYSTEM], "texts", |_, _, _| true);
    compare_cut(&[MAC_SYSTEM], |_, _| true);
    compare_carets(&[MAC_SYSTEM]);
}

#[test]
fn themes() {
    for (asked, want) in
        [(None, true), (Some(""), true), (Some("cocoa"), true), (Some("gtk3"), false), (Some("gtk3:cocoa"), false)]
    {
        assert_eq!(super::emit::themed(asked), want, "{asked:?}");
    }
}

/// Where Qt's window shows glyphs on macOS, and how heavy.
#[test]
#[cfg(target_vendor = "apple")]
fn pixels() {
    let mut report = Report(Vec::new(), 0);
    let t = engine(MAC_PIXELS);
    for (look, dark) in [("G", true), ("L", false)] {
        t.set_dark(dark);
        for (line, f) in rows(MAC_PIXELS, look) {
            report.1 += 1;
            let mut c = plain(&t, f[0], f[2]);
            c.render = if f[1] == "Native" { TextRender::Native } else { TextRender::Qt };
            let scale = numbers(f[3])[0];
            let all = emitted(&t, &c, 0.0, 0.0, scale);
            let (qt, got) = (numbers(f[4]), covered(&t, &all, 64).map(f64::from));
            let ink = glyphs(&all).iter().flat_map(|i| mask(&t, i)).map(|c| f64::from(c) / 255.0).sum::<f64>();
            let heavier = ink / numbers(f[5])[0];
            if got.iter().zip(&qt).any(|(a, b)| (a - b).abs() > 1.0) || !(0.95..1.05).contains(&heavier) {
                report.0.push(format!(
                    "{line}: {} {} {:?} x{scale}: {got:?} not {qt:?}, ink {heavier:.3}",
                    f[0], f[1], f[2]
                ));
            }
        }
    }
    report.done("pictures");
}

/// On Linux Qt's box is of whole pixels around each hinted glyph and this engine's is exact, so they are only near.
#[test]
fn tight_bounds() {
    let mut report = Report(Vec::new(), 0);
    for data in [ALL, MAC_ALL] {
        let t = engine(data);
        for (line, f) in rows(data, "A").filter(|(_, f)| !f[2].trim().is_empty()) {
            report.1 += 1;
            let (r, qt) = (t.tight_bounds(&unescape(f[2]), &font(f[0])), numbers(f[4]));
            let off = [r.x - qt[0], r.y - qt[1], qt[0] + qt[2] - r.right(), qt[1] + qt[3] - r.bottom()];
            // Qt measures capitals made of small letters a pixel off.
            let exact = data == MAC_ALL && !f[0].contains("caps:");
            let near = if exact { -0.1..=0.1 } else { -1.5..=2.0 };
            if off.iter().any(|o| !near.contains(o)) {
                report.0.push(format!("{line}: {} {:?} {off:.2?}", f[0], f[2]));
            }
        }
    }
    report.done("tight bounds");
}

#[test]
fn glyphs_land_where_qt_draws_them() {
    let t = engine(ALL);
    let c = plain(&t, FLEX, "HI");
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    assert_eq!(glyphs(&all).len(), 2);
    // Read off a grab of Qt's window. `pixels` has those of macOS.
    assert_eq!(drawn(&t, &all), [2.0, 5.0, 17.0, 19.0]);
    let twice = drawn(&t, &emitted(&t, &c, 0.0, 0.0, 2.0));
    assert!(twice[3] - twice[1] >= 27.0 && twice[2] - twice[0] >= 29.0, "{twice:?}");
}

#[test]
fn native_text_stays_on_whole_pixels() {
    let t = engine(ALL);
    let mut c = plain(&t, FLEX, "Hillimanjaro");
    let looks = |c: &TextCmd, x: f64| -> Vec<_> {
        emitted(&t, c, x, 0.0, 1.0).iter().map(|i| (i.rect.map(|v| v - x.floor() as f32), i.uv)).collect()
    };
    assert_ne!(looks(&c, 10.0), looks(&c, 10.5), "subpixel positions");
    c.render = TextRender::Native;
    // As Qt: the item goes to a whole pixel, wherever its text is in it, and that stays the same.
    c.origin = Point::new(0.3, 0.4);
    let at = |x: f64, y: f64| -> Vec<_> {
        emitted(&t, &c, x, y, 1.0).iter().map(|i| ([i.rect[0] - 10.0, i.rect[1] - 20.0], i.uv)).collect()
    };
    let still = at(10.0, 20.0);
    let moved = |x: f32, y: f32| -> Vec<_> { still.iter().map(|(r, uv)| ([r[0] + x, r[1] + y], *uv)).collect() };
    for (by, whole) in [(-0.5, 0.0), (0.49, 0.0), (0.5, 1.0), (1.2, 1.0)] {
        assert_eq!(at(10.0 + by, 20.0), moved(whole, 0.0), "{by} across");
        assert_eq!(at(10.0, 20.0 + by), moved(0.0, whole), "{by} down");
    }
    // Pens stand on quarters of a pixel in it.
    let masks: std::collections::HashSet<_> = still.iter().map(|i| i.1.map(f32::to_bits)).collect();
    assert!(masks.len() > 9, "{} masks for 9 letters", masks.len());
}

#[test]
fn lines_are_drawn_where_qt_draws_them() {
    let t = engine(ALL);
    // Read off a grab of Qt's window, for four spaces.
    for (what, top) in [("underline", 23.0), ("strikeout", 13.0), ("overline", 0.0)] {
        let mut f = font(FLEX);
        match what {
            "underline" => f.underline = true,
            "strikeout" => f.strikeout = true,
            _ => f.overline = true,
        }
        let mut c = cmd(&t, &TextRequest::new("    ", f));
        c.style = TextStyleEffect::Raised(RED);
        let all = emitted(&t, &c, 0.0, 0.0, 1.0);
        assert_eq!(all.len(), 1, "a style doesn't copy the {what}");
        assert_eq!((all[0].rect, all[0].params[1]), ([0.0, top, 18.0, 2.0], KIND_RECT), "{what}");
    }
}

#[test]
fn selection_and_styles() {
    let t = engine(ALL);
    let mut c = plain(&t, FLEX, "HIH");
    c.selection = Some((1..2, RED, BLACK));
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    let back = of_kind(&all, KIND_RECT);
    assert_eq!((all[0].params[1], back.len()), (KIND_RECT, 1), "one box, behind the text");
    let rects = c.layout.range_rects(1..2);
    assert_eq!(back[0].rect[0], rects[0].x.round() as f32);
    let fills: Vec<_> = glyphs(&all).iter().map(|i| i.fill).collect();
    assert_eq!(fills, [[0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]]);

    c.selection = None;
    c.style = TextStyleEffect::Outline(RED);
    let all = emitted(&t, &c, 0.0, 0.0, 1.0);
    assert_eq!(all.len(), 15, "four copies behind the text");
    assert!(all[..12].iter().all(|i| i.fill[0] == 1.0) && all[12..].iter().all(|i| i.fill[0] == 0.0));
}

#[test]
fn clip_opacity_and_transforms() {
    let t = engine(ALL);
    let c = cmd(&t, &TextRequest::new("a\nb\nc\nd\ne\nf\ng\nh", font(FLEX)));
    let mut out = Vec::new();
    let clip = [0.0, 0.0, 100.0, 20.0];
    assert!(t.emit(&c, Affine::IDENTITY, clip, 0.5, &mut out));
    assert!((1..8).contains(&out.len()), "lines far below the clip are left out: {}", out.len());
    assert!(out.iter().all(|i| i.clip == clip && i.fill == [0.0, 0.0, 0.0, 0.5]));

    let turned = Affine([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]);
    let before = out.len();
    assert!(!t.emit(&c, turned, CLIP, 1.0, &mut out));
    assert_eq!(out.len(), before);
    assert_eq!(t.outline_path(&c).len(), 1);
}

fn box_of(p: &Path) -> Rect {
    let points: Vec<Point> =
        p.0.iter()
            .flat_map(|e| match *e {
                PathEl::Move(a) | PathEl::Line(a) => vec![a],
                PathEl::Quad(a, b) => vec![a, b],
                PathEl::Cubic(a, b, c) => vec![a, b, c],
                _ => vec![],
            })
            .collect();
    let span =
        |v: fn(&Point) -> f64| points.iter().map(v).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let ((x0, x1), (y0, y1)) = (span(|p| p.x), span(|p| p.y));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

#[test]
fn outlines_cover_what_is_drawn() {
    let t = engine(ALL);
    let mut c = plain(&t, FLEX, "HI");
    c.origin = Point::new(30.0, 40.0);
    let paths = t.outline_path(&c);
    let b = box_of(&paths[0].0);
    let ink = c.layout.ink();
    let near = |a: f64, b: f64| (a - b).abs() < 0.01;
    assert!(
        near(b.x, ink.x + 30.0) && near(b.y, ink.y + 40.0) && near(b.w, ink.w) && near(b.h, ink.h),
        "{b:?} {ink:?}"
    );
    let px = drawn(&t, &emitted(&t, &c, 0.0, 0.0, 1.0));
    assert!((f64::from(px[0]) - b.x).abs() <= 1.0 && (f64::from(px[3]) - b.bottom()).abs() <= 1.0, "{b:?} {px:?}");
}

#[test]
fn icons_follow_their_axes() {
    let t = engine(ALL);
    let picture = |axes: &str| {
        let c = plain(&t, &format!("{ICONS};axes:{axes}"), "settings");
        let all = emitted(&t, &c, 0.0, 0.0, 1.0);
        assert_eq!(all.len(), 1, "one glyph");
        assert_eq!(c.layout.size().w, 24.0);
        let covered: u32 = mask(&t, &all[0]).iter().map(|&c| u32::from(c)).sum();
        (covered, t.outline_path(&c)[0].0.clone())
    };
    let plain = picture("FILL=0");
    for axes in ["FILL=1", "FILL=0,wght=700", "GRAD=200", "opsz=48"] {
        let other = picture(axes);
        assert!(other.1 != plain.1, "{axes} changes the outline");
        assert!(other.0 != plain.0, "{axes} changes the mask");
    }
    assert!(picture("FILL=1").0 > plain.0);
}

#[test]
fn explicit_axes_win_over_the_weight() {
    let t = engine(VAR);
    let wide = |spec: &str| t.advance("Hamburgefonstiv", &font(&format!("{FLEX};{spec}")));
    assert_eq!(wide("weight:700;axes:wght=100"), wide("axes:wght=100"));
    assert_eq!(wide("weight:700"), wide("axes:wght=700"));
    assert!(wide("weight:700") > wide("weight:400"));
}

#[test]
fn large_glyphs_are_drawn() {
    let t = engine(ALL);
    for size in [100, 300, 1000] {
        let c = plain(&t, &format!("family:Google Sans Flex;size:{size}"), "M");
        assert_eq!(emitted(&t, &c, 0.0, 0.0, 1.0).len(), 1, "{size} px");
    }
}

/// Many glyphs are filled together after they took their places, on several threads. On macOS CoreText fills each at once.
#[cfg(target_os = "linux")]
#[test]
fn glyphs_filled_together_come_out_the_same() {
    let (at_once, together) = (engine(ALL), engine(ALL));
    let draw = |t: &RuneText| {
        let text = "The quick brown fox jumps over the lazy dog, 0123456789 times. ".repeat(4);
        let texts = [(FLEX, 1.0), (FLEX, 1.5), (FLEX, 3.0)].map(|(f, k)| emitted(t, &plain(t, f, &text), 0.3, 0.7, k));
        texts.concat()
    };
    together.begin_frame(0);
    let (one, all) = (draw(&at_once), draw(&together));
    assert!(!at_once.painter.borrow().atlas.has_pending_fills());
    assert!(together.painter.borrow().atlas.has_pending_fills());
    together.with_atlas(&mut |_| ());
    assert!(!together.painter.borrow().atlas.has_pending_fills());
    assert_eq!(one.len(), all.len());
    for (a, b) in one.iter().zip(&all) {
        assert!(a.rect == b.rect && mask(&at_once, a) == mask(&together, b));
    }
}

#[test]
fn asking_again_comes_from_the_caches() {
    let t = engine(ALL);
    let mut r = TextRequest::new("some words to wrap", font(FLEX));
    r.wrap = TextWrap::Word;
    r.width = Some(60.0);
    let a = t.layout(&r);
    assert!(Rc::ptr_eq(&a, &t.layout(&r.clone())));
    r.width = Some(90.0);
    assert!(!Rc::ptr_eq(&a, &t.layout(&r)));
    assert_eq!(t.cached(), (2, 1), "shaped once for both widths");
    let epoch = t.epoch();
    let file = font_dir().join("notable/Notable-Regular.ttf");
    assert_eq!(t.add_font_file(&file).unwrap(), ["Notable"]);
    assert_eq!(t.epoch(), epoch, "it is there already");
    t.add(FontBlob::from_vec(std::fs::read(file).unwrap())).unwrap();
    assert!(t.epoch() > epoch);
    assert_eq!(t.cached(), (0, 0));
    // What nobody has any more goes, but for a little.
    let kept: Vec<_> = (0..3000).map(|i| t.layout(&TextRequest::new(format!("kept {i}"), font(FLEX)))).collect();
    assert_eq!(t.cached(), (3000, 3000));
    drop(kept);
    assert!(t.cached().0 < 600 && t.cached().1 < 600, "{:?}", t.cached());
    let often = TextRequest::new("asked for often", font(FLEX));
    let first = Rc::downgrade(&t.layout(&often));
    for i in 0..20_000 {
        t.advance(&format!("text {i}"), &r.font);
        t.layout(&often);
    }
    assert!(first.strong_count() > 0);
    assert!(t.cached().1 < 1200, "{:?}", t.cached());
}

#[test]
fn an_app_can_ask_for_the_typographic_line() {
    let mut file = std::fs::read(font_dir().join("dm-serif-display/DMSerifDisplay-Regular.ttf")).unwrap();
    // This one has the same line in both, so lower the typographic one.
    let record = file.windows(4).position(|w| w == b"OS/2").unwrap();
    let table = u32::from_be_bytes(file[record + 8..record + 12].try_into().unwrap()) as usize;
    for (at, v) in [(68, 800i16), (70, -200), (72, 100)] {
        file[table + at..table + at + 2].copy_from_slice(&v.to_be_bytes());
    }
    let t = RuneText::with_rules(Rules::FreeType);
    let family = t.add(FontBlob::from_vec(file)).unwrap().remove(0);
    let line = |typographic_line| {
        let m = t.metrics(&FontSpec {
            families: vec![family.as_str().into()],
            pixel_size: 100.0,
            typographic_line,
            ..Default::default()
        });
        [m.ascent, m.descent, m.leading].map(f64::round)
    };
    assert_eq!(line(false), [104.0, 34.0, 0.0]);
    assert_eq!(line(true), [80.0, 20.0, 10.0]);
    assert_eq!(line(false), [104.0, 34.0, 0.0]);
}

#[test]
fn a_font_that_isnt_one_is_an_error() {
    let t = RuneText::new();
    assert!(t.add(FontBlob::from_vec(vec![1, 2, 3])).is_err());
    assert!(t.add_font_file(std::path::Path::new("/nonexistent.ttf")).is_err());
}

#[test]
#[ignore = "needs an installed colour emoji font"]
fn emoji_are_images() {
    let t = engine(ALL);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = seen.clone();
    t.set_image_placer(Box::new(move |_, size| {
        log.borrow_mut().push(size);
        None
    }));
    let c = plain(&t, FLEX, "a😀");
    emitted(&t, &c, 0.0, 0.0, 1.0);
    assert_eq!(seen.borrow().len(), 1);
    // A family, a keycap and a flag are one image each. The digit and the signs stay text.
    emitted(&t, &plain(&t, FLEX, "👨‍👩‍👧 1 1️⃣ 🇩🇪 © →"), 0.0, 0.0, 1.0);
    assert_eq!(seen.borrow().len(), 4);
}

/// Writes `$DUX_TEXT_PICTURE`, or `dux-text.ppm` in the temporary folder, to look at.
#[test]
#[ignore = "writes a picture"]
fn picture() {
    let t = engine(ALL);
    let (w, h, k) = (520, 330, 2.0);
    let mut px = vec![[255.0_f32; 3]; w * h * 4];
    let mut y = 10.0;
    let long = "The quick brown fox jumps over the lazy dog, AVA fi 0123";
    for (spec, text, x) in [
        (FLEX, long, 0.0),
        ("family:Google Sans Flex;size:13", long, 0.3),
        ("family:Google Sans Flex;size:13;weight:700", long, 0.0),
        ("family:FiraCode Nerd Font;size:13;italic:1", "fn main() -> i32 { a != b }", 0.0),
        ("family:Notable;size:16;weight:700", "Notable, bold", 0.0),
        (ICONS, "settings", 0.0),
        ("family:DCommon Material Symbols Rounded;size:24;axes:FILL=1,wght=700", "favorite", 0.0),
        (FLEX, "שלום abc 日本語 مرحبا → ok", 0.0),
    ] {
        let c = plain(&t, spec, text);
        for i in emitted(&t, &c, 10.0 + x, y, k) {
            let m = mask(&t, &i);
            let (iw, stride) = (i.rect[2] as usize, w * 2);
            for (n, &cov) in m.iter().enumerate() {
                let (px_x, px_y) = (i.rect[0] as usize + n % iw, i.rect[1] as usize + n / iw);
                if px_x < stride && px_y < h * 2 {
                    let a = (f32::from(cov) / 255.0).powf(i.params[3]);
                    px[px_y * stride + px_x] = px[px_y * stride + px_x].map(|v| v * (1.0 - a));
                }
            }
        }
        y += 38.0;
    }
    let mut out = format!("P6 {} {} 255\n", w * 2, h * 2).into_bytes();
    out.extend(px.iter().flatten().map(|&v| v as u8));
    let to = std::env::var_os("DUX_TEXT_PICTURE").map(PathBuf::from);
    std::fs::write(to.unwrap_or_else(|| std::env::temp_dir().join("dux-text.ppm")), out).unwrap();
}

/// What [`RuneText::repeat`] adds for a text it has seen, against what drawing it anew gives.
#[test]
fn a_text_drawn_again_comes_out_the_same() {
    use crate::render::Glyph;
    let t = engine(MAC_ALL);
    let mut request = TextRequest::new("Two lines of text\nand a red word", font(FLEX));
    request.spans = vec![TextSpan { color: Some(RED), rise: 3.0, ..span(24..27, font(FLEX)) }];
    let c = cmd(&t, &request);
    let clip = [30.0, 0.0, 170.0, 60.0];
    let mut repeated = 0;
    for step in 0..40 {
        // Down by fractions of a pixel, as a list scrolls.
        let m = Affine([1.5, 0.0, 0.0, 1.5, 10.3, f64::from(step) * 0.37]);
        let (mut out, mut anew) = (Vec::new(), Vec::new());
        if t.repeat(&c, m, (clip, 7), 0.5, &mut out).is_none() {
            assert!(out.is_empty());
            assert!(t.emit(&c, m, clip, 0.5, &mut anew));
            continue;
        }
        repeated += 1;
        assert!(t.emit(&c, m, clip, 0.5, &mut anew));
        let anew = anew.iter().filter_map(|i| {
            assert_eq!(i.params[1], KIND_FRINGED);
            Glyph::cut(i.rect, [i.uv[0], i.uv[1]], crate::render::ink(i.fill), clip, 7)
        });
        assert_eq!(out, anew.collect::<Vec<_>>(), "{step}");
        assert!(out.len() > 8);
    }
    assert!(repeated > 25, "{repeated}");
    let selected = TextCmd { selection: Some((0..3, RED, BLACK)), ..c };
    assert!(t.repeat(&selected, Affine::IDENTITY, (CLIP, 0), 1.0, &mut Vec::new()).is_none());
}

/// As above, for native text, whose glyphs stand on whole pixels wherever the text is.
#[test]
fn native_text_drawn_again_comes_out_the_same() {
    use crate::render::Glyph;
    let dark = Color::rgba(0.1, 0.1, 0.2, 1.0);
    for data in [ALL, MAC_ALL] {
        let t = engine(data);
        let mut request = TextRequest::new("Two lines of text\nand a red word, מילה too", font(FLEX));
        request.spans = vec![TextSpan { color: Some(RED), rise: 3.0, ..span(24..27, font(FLEX)) }];
        let mut c = TextCmd { render: TextRender::Native, origin: Point::new(0.25, 1.5), ..cmd(&t, &request) };
        let clip = [30.0, 0.0, 170.0, 60.0];
        let mut repeated = 0;
        for step in 0..120 {
            let at = (step % 40) as f64;
            // Fractions both ways, halves among them, and now and then another scale, colour or empty atlas.
            let k = [1.0, 1.5, 1.25][step as usize / 40];
            c.color = if step % 40 < 20 { dark } else { Color::WHITE };
            if step == 90 {
                t.start_over();
            }
            let m = Affine([k, 0.0, 0.0, k, 10.0 + at * 0.35, 40.0 - at * 1.25]);
            let (mut out, mut anew) = (Vec::new(), Vec::new());
            let again = t.repeat(&c, m, (clip, 7), 0.5, &mut out);
            assert!(t.emit(&c, m, clip, 0.5, &mut anew));
            let Some(again) = again else {
                assert!(out.is_empty());
                continue;
            };
            repeated += 1;
            let (mut paints, mut area) = (Vec::new(), None::<[f32; 4]>);
            let anew = anew.iter().filter_map(|i| {
                assert_eq!((i.params[1], Some(i.params[2] as u8)), (KIND_GLYPH, again.page));
                Glyph::grey(i, clip, 7, &mut paints)
            });
            let anew: Vec<_> = anew.collect();
            for g in &out {
                let r = g.rect.map(f32::from);
                let a = area.get_or_insert(r);
                *a = [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])];
            }
            assert_eq!(out, anew, "{step}");
            if let Some(a) = area {
                let all = again.area.expect("bounds of native glyphs");
                assert!(all[0] <= a[0] && all[1] <= a[1] && all[2] >= a[2] && all[3] >= a[3], "{a:?} in {all:?}");
            }
        }
        assert!(repeated > 95, "{repeated}");
    }
}

/// As above, for text that is drawn at every quarter of a pixel, from the first time on.
#[test]
#[cfg(not(target_vendor = "apple"))]
fn grey_text_drawn_again_comes_out_the_same() {
    use crate::render::Glyph;
    let t = engine(ALL);
    let mut request = TextRequest::new("Two lines of text\nand a red word, מילה too", font(FLEX));
    request.spans = vec![TextSpan { color: Some(RED), rise: 3.0, ..span(24..27, font(FLEX)) }];
    let mut c = TextCmd { origin: Point::new(0.25, 1.5), ..cmd(&t, &request) };
    let clip = [30.0, 0.0, 170.0, 60.0];
    for step in 0..200 {
        let at = f64::from(step % 40);
        let k = [1.0, 1.5, 1.25, 1.0, 2.0][step as usize / 40];
        c.color = if step % 40 < 20 { BLACK } else { Color::WHITE };
        if step == 90 {
            t.start_over();
        }
        if step == 130 {
            t.painter.borrow_mut().greys.generation = Default::default();
        }
        // Up by odd fractions, and now and then across.
        let m = Affine([k, 0.0, 0.0, k, 10.0 + (at / 15.0).floor() * 0.35, 40.0 - at * 1.137]);
        let (mut out, mut anew, mut paints) = (Vec::new(), Vec::new(), Vec::new());
        t.begin_frame(0);
        let again = t.repeat(&c, m, (clip, 7), 0.5, &mut out).expect("a plain text");
        assert!(t.emit(&c, m, clip, 0.5, &mut anew));
        let anew: Vec<_> = anew
            .iter()
            .filter_map(|i| {
                assert_eq!((i.params[1], Some(i.params[2] as u8)), (KIND_GLYPH, again.page));
                Glyph::grey(i, clip, 7, &mut paints)
            })
            .collect();
        assert_eq!(out, anew, "{step}");
        let all = again.area.unwrap();
        for g in &out {
            let r = g.rect.map(f32::from);
            assert!(all[0] <= r[0] && all[1] <= r[1] && all[2] >= r[2] && all[3] >= r[3], "{r:?} in {all:?}");
        }
        assert!(at > 20.0 || out.len() > 4, "{step}: {}", out.len());
    }
    let selected = TextCmd { selection: Some((0..3, RED, BLACK)), ..c };
    assert!(t.repeat(&selected, Affine::IDENTITY, (CLIP, 0), 1.0, &mut Vec::new()).is_none());
}

/// Of a shape's pixels, by which of 16 × 16 points in each are inside, however often it goes around them.
fn union_of(p: &Path, [x0, y0, x1, y1]: [f32; 4]) -> Vec<f64> {
    let mut lines: Vec<[Point; 2]> = Vec::new();
    let (mut at, mut start) = (Point::default(), Point::default());
    for e in &p.0 {
        let c = match *e {
            PathEl::Move(p) => {
                (at, start) = (p, p);
                continue;
            }
            PathEl::Line(p) => [at, at, p, p],
            PathEl::Quad(a, p) => [at, a, a, p],
            PathEl::Cubic(a, b, p) => [at, a, b, p],
            PathEl::Close => [at, at, start, start],
        };
        for i in 1..=16 {
            let t = f64::from(i) / 16.0;
            let mix = |f: fn(Point) -> f64| {
                let [a, b, c, d] = c.map(f);
                let s = 1.0 - t;
                match e {
                    PathEl::Quad(..) => s * s * a + 2.0 * s * t * b + t * t * d,
                    _ => s * s * s * a + 3.0 * s * t * (s * b + t * c) + t * t * t * d,
                }
            };
            let next = Point::new(mix(|p| p.x), mix(|p| p.y));
            lines.push([at, next]);
            at = next;
        }
    }
    let (w, h) = ((x1 - x0) as usize * 16, (y1 - y0) as usize * 16);
    let mut sums = vec![0; w * h / 256];
    for row in 0..h {
        let y = f64::from(y0) + (row as f64 + 0.5) / 16.0;
        let mut crossed: Vec<(f64, i32)> = lines
            .iter()
            .filter(|[a, b]| (a.y <= y) != (b.y <= y))
            .map(|[a, b]| (a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x), if a.y <= y { 1 } else { -1 }))
            .collect();
        crossed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut around = 0;
        for pair in crossed.windows(2) {
            around += pair[0].1;
            let part = |x: f64| (((x - f64::from(x0)) * 16.0 - 0.5).ceil().max(0.0) as usize).min(w);
            for x in if around == 0 { 0..0 } else { part(pair[0].0)..part(pair[1].0) } {
                sums[row / 16 * (w / 16) + x / 16] += 1;
            }
        }
    }
    sums.into_iter().map(|n| f64::from(n) / 256.0).collect()
}

/// The icons with a pixel that isn't covered though it and all around it are inside the shape.
fn holes(rules: &str, render: TextRender, fill: u8, size: u32, step: usize) -> Vec<String> {
    let t = engine(rules);
    let (mut seen, mut bad) = (0, Vec::new());
    for code in (0xe000..0xf8ff).step_by(step) {
        let icon = char::from_u32(code).unwrap().to_string();
        let spec = format!("family:DCommon Material Symbols Rounded;size:{size};axes:FILL={fill}");
        let c = TextCmd { render, ..plain(&t, &spec, &icon) };
        let all = emitted(&t, &c, 0.0, 0.0, 1.0);
        let Some(g) = glyphs(&all).first().copied() else { continue };
        seen += 1;
        let m = mask(&t, g);
        let [x, y, w, h] = g.rect;
        let u = union_of(&t.outline_path(&c)[0].0, [x, y, x + w, y + h]);
        let (w, h) = (w as i32, h as i32);
        let full = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && u[(y * w + x) as usize] == 1.0;
        let deep = |x: i32, y: i32| (-1..=1).all(|a| (-1..=1).all(|b| full(x + a, y + b)));
        let least = (0..w * h).filter(|i| deep(i % w, i / w)).map(|i| m[i as usize]).min().unwrap_or(255);
        // Qt has fainter ones too: a contour that turns as a hole gets thinner, and leaves what it touched.
        if least < 150 {
            bad.push(format!("{code:x}: {least}"));
        }
    }
    assert!(seen > 0, "no icon was drawn");
    bad
}

#[test]
fn icons_whose_contours_overlap_have_no_seams() {
    let step = std::env::var("DUX_ICON_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(7);
    std::thread::scope(|s| {
        for fill in [0, 1] {
            for size in [20, 22] {
                s.spawn(move || {
                    let bad = holes(MAC_ALL, TextRender::Native, fill, size, step);
                    assert!(bad.is_empty(), "FILL {fill}, {size} px: {bad:?}");
                });
            }
        }
    });
}

#[test]
fn other_letters_look_different() {
    let t = engine(ALL);
    // Digits are as wide as each other, and "ffi" in some fonts is one glyph for three letters.
    for (a, b) in [("12", "21"), ("ffi 1", "ffi 2"), ("a long line of words 1", "a long line of words 2")] {
        assert_ne!(t.looks(&plain(&t, FLEX, a)), t.looks(&plain(&t, FLEX, b)), "{a}");
        assert_eq!(t.looks(&plain(&t, FLEX, a)), t.looks(&plain(&t, FLEX, a)), "{a}");
    }
}

#[test]
fn a_paragraph_is_as_its_layout() {
    let t = engine(ALL);
    let mut how = TextRequest::new("", font(FLEX));
    (how.width, how.wrap) = (Some(200.0), TextWrap::Word);
    let how = Rc::new(how);
    let text =
        |i: usize| -> Rc<str> { format!("{i} Hillimanjaro office waves {}", "to and fro ".repeat(i % 40)).into() };
    // With formats too, for the second half.
    let whole = {
        let how = how.clone();
        move |i: usize| {
            let mut r = TextRequest { text: text(i % 1500), ..(*how).clone() };
            if i >= 1500 {
                let (font, link) = (FontSpec { weight: 700, ..r.font.clone() }, Some("x".into()));
                r.spans =
                    vec![TextSpan { range: 2..9, font, color: None, background: None, link, rise: 0.0, object: None }];
            }
            r
        }
    };
    let row = |i: usize| {
        let whole = whole.clone();
        if i < 1500 { t.paragraph(text(i), &how) } else { t.formatted(Rc::new(move |_| whole(i))) }
    };
    let rows: Vec<_> = (0..3000).map(row).collect();
    // Those of most are gone by now.
    assert!(t.near.borrow().len() < 2000, "{}", t.near.borrow().len());
    for i in [0, 7, 39, 1500, 2999, 0] {
        let own = t.layout(&whole(i));
        let (a, b) = (&rows[i], &own);
        let of = |l: &Rc<dyn TextLayout>| (l.size(), l.natural_width(), l.lines().to_vec(), l.truncated(), l.ink());
        assert_eq!(of(a), of(b), "{i}");
        for at in [0, 5, 9, whole(i).text.len()] {
            assert_eq!(a.caret(at, Affinity::After), b.caret(at, Affinity::After));
            assert_eq!(a.range_rects(0..at), b.range_rects(0..at));
            let p = Point::new(at as f64 * 3.0, at as f64);
            assert_eq!(a.hit(p), b.hit(p));
            assert_eq!(a.link_at(p), b.link_at(p));
        }
        let drawn = |l: &Rc<dyn TextLayout>| {
            let mut c = plain(&t, FLEX, "");
            c.layout = l.clone();
            emitted(&t, &c, 0.0, 0.0, 1.0).iter().map(|i| (i.rect, i.uv)).collect::<Vec<_>>()
        };
        assert_eq!(drawn(a), drawn(b), "{i}");
    }
}

#[test]
#[ignore = "driven by testdata/fallback.py and fontconfigs.py, in a fresh process for each locale or preset"]
#[cfg(target_os = "linux")]
fn probe_fallback() {
    if std::env::var_os("WARM_FONTS").is_some() {
        installed::default_family();
    }
    use rune_font::Tag;
    let t = engine(VAR);
    t.add_font_file(&font_dir().join("nerd-fonts/FiraCodeNerdFont-Regular.ttf")).unwrap();
    for input in std::fs::read_to_string(std::env::var("PROBE").unwrap()).unwrap().lines() {
        let (weight, s) = input.split_once('\t').unwrap();
        let spec = if weight == "mono" {
            "family:FiraCode Nerd Font;size:11".to_string()
        } else {
            let primary = std::env::var("PROBE_FAMILY").unwrap_or_else(|_| "Google Sans Flex".into());
            format!("family:{primary};size:14;weight:{weight}")
        };
        let f = t.font(&font(&spec));
        let start = std::time::Instant::now();
        let sh = t.shape(s, None, &f, &[]);
        let elapsed = start.elapsed();
        let l = t.layout(&request(&spec, "", s));
        let mut files = Vec::new();
        let mut descent = 0;
        for r in &sh.runs {
            let face = fonts::font_ref(&r.face.data).unwrap();
            let name = face.table_data(Tag::new(*b"name")).unwrap();
            let id = name.iter().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(*b)));
            if files.last() != Some(&id) {
                files.push(id);
            }
            descent = descent.max(r.height[1]);
        }
        let ids = files.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        println!(
            "RUN\t{ids}\t{}\t{}\t{}\t{}\t{}",
            l.lines()[0].baseline,
            f64::from(descent) / 64.,
            l.size().h,
            f64::from(sh.width(0..sh.len())) / 64.,
            elapsed.as_nanos()
        );
    }
    let start = std::time::Instant::now();
    let sans = installed::preferences::families(false);
    println!("INDEX\t{}", start.elapsed().as_nanos());
    for names in [sans, installed::preferences::families(true)] {
        println!(
            "PREFER\t{}\t{}",
            names.len(),
            std::mem::size_of_val(names) + names.iter().map(String::capacity).sum::<usize>()
        );
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs DejaVu Sans"]
fn rtl_ligature_pen() {
    let t = RuneText::new();
    let spec = "family:DejaVu Sans;size:14";
    let f = t.font(&font(spec));
    let sh = t.shape("الأخيرة", None, &f, &[]);
    let mut pens = Vec::new();
    for c in 0..sh.len() {
        for g in sh.glyphs(c) {
            pens.push((g.id, sh.width(c + 1..sh.len()) as f32 / 64. + g.x));
        }
    }
    assert_eq!(
        pens,
        [(1365, 35.890625), (5361, 27.90625), (5281, 19.265625), (5358, 15.046875), (5288, 7.328125), (1367, 0.)]
    );
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs DejaVu Sans, DejaVu Sans Mono and Noto Color Emoji"]
fn fallback_keeps_the_primary_line_except_for_emoji() {
    let t = engine(VAR);
    let spec = "family:Google Sans Flex;size:14";
    // QTextLayout 6.12.1, DejaVu Sans, DejaVu Sans Mono and Noto Color Emoji.
    for (s, baseline, height, width) in [
        ("الأخيرة", 13.515625, 18., 39.765625),
        ("שלום", 13.515625, 18., 30.953125),
        ("😀", 11.046875, 14., 14.875),
        ("😀.txt", 13.515625, 18., 40.453125),
        ("😀,1.2", 13.515625, 18., 32.265625),
        ("☀", 13.515625, 18., 12.546875),
    ] {
        let l = t.layout(&request(spec, "", s));
        assert_eq!((l.lines()[0].baseline, l.size().h, l.size().w), (baseline, height, width), "{s}");
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs DejaVu Sans Mono as the first fixed-pitch Arabic fallback"]
fn arabic_clock_in_a_fixed_cell_font() {
    let t = RuneText::new();
    t.add_font_file(&font_dir().join("nerd-fonts/FiraCodeNerdFont-Regular.ttf")).unwrap();
    let l = t.layout(&request("family:FiraCode Nerd Font;size:11", "", "10 ص"));
    assert_eq!((l.lines()[0].baseline, l.size().h, l.size().w), (10.203125, 14., 26.90625));
}

#[test]
fn hit_at_a_midpoint_and_at_the_visual_end() {
    // Qt 6.12.1 TextInput.positionAt with Google Sans Flex at 14 pixels.
    let t = engine(ALL);
    let face = font("family:Google Sans Flex;size:14");
    let l = t.layout(&TextRequest::new("some words here", face.clone()));
    assert_eq!(l.hit(Point::new(53., 6.)).0, 6);
    assert_eq!(l.hit(Point::new(54., 6.)).0, 7);
    let text = "שלוםpasted";
    let l = t.layout(&TextRequest::new(text, face));
    let left = l.lines()[0].rect.x;
    assert_eq!(l.hit(Point::new(left, 6.)).0, text.len());
    assert_eq!(l.hit(Point::new(left + 1., 6.)).0, "שלום".len());
}

#[test]
fn caret_at_digits_inside_a_rtl_run_of_ltr_text() {
    // Qt 6.12.1, TextInput: advancing from position 8 through 11 goes
    // left to right across the digits, including both boundaries.
    let text = "abc אבג 123 العربية";
    let t = engine(ALL);
    let layout = t.layout(&TextRequest::new(text, font(FLEX)));
    let first = text.find('1').unwrap();
    let xs = [0, 1, 2, 3].map(|i| layout.caret(first + i, Affinity::After).x);
    assert!(xs.windows(2).all(|p| p[0] < p[1]), "{xs:?}");
}

#[test]
#[cfg(target_os = "linux")]
fn punctuation_after_rtl_text_does_not_kern_into_a_latin_extension() {
    // Qt 6.12.1, Google Sans Flex 14: the dot advances 3.328125 after
    // either script, but 2.640625 in "abc.txt".
    let t = engine(ALL);
    let dot = |s: &str| {
        let l = t.layout(&TextRequest::new(s, font("family:Google Sans Flex;size:14")));
        let at = s.find('.').unwrap();
        l.caret(at + 1, Affinity::After).x - l.caret(at, Affinity::After).x
    };
    for s in ["a ג.txt", "a ب.txt"] {
        assert_eq!(dot(s), dot("a ג.x"), "{s}");
    }
    assert!(dot("abc.txt") < dot("a ג.txt"));
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs Noto Sans CJK fallback"]
fn wrapped_common_characters_keep_cjk_item_metrics() {
    let t = engine(VAR);
    // Qt 6.12.1, PlainText. A soft wrap does not start a new script item.
    for (s, height) in [("東京 123", 36.), ("東京 2.4 kB", 36.), ("東京 abc", 33.), ("東京\n123", 33.)] {
        let l = t.layout(&request("family:Google Sans Flex;size:12", "wrap:Wrap;width:33", s));
        assert_eq!(l.size().h, height, "{s}");
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs Noto Sans Devanagari fallback"]
fn last_cluster_with_a_pre_base_vowel() {
    let t = engine(VAR);
    // Qt 6.12.1 Text.contentWidth at 12 pixels.
    for (s, width) in [
        ("रवि", 20.578125),
        ("शनि", 23.875),
        ("कि", 17.875),
        ("क्षि", 17.796875),
        ("क्षि ", 14.5),
        ("हिन्दी", 24.328125),
        ("गुरु", 14.53125),
    ] {
        let l = t.layout(&request("family:Google Sans Flex;size:12", "", s));
        assert_eq!(l.size().w, width, "{s}");
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs Noto Sans CJK JP and DejaVu Sans"]
fn arrows_in_japanese_labels() {
    if std::env::var("LC_ALL").as_deref() != Ok("ja_JP.UTF-8") {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .env("LC_ALL", "ja_JP.UTF-8")
                .args(["arrows_in_japanese_labels", "--ignored"])
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let t = engine(VAR);
    // Qt 6.12.1 Text.contentWidth under ja_JP.
    for (s, width) in [("東京", 24.), ("↑↓", 24.), ("←→ 東京", 50.6875)] {
        let l = t.layout(&request("family:Google Sans Flex;size:12", "", s));
        assert_eq!(l.size().w, width, "{s}");
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs Noto Sans CJK fallback"]
fn wrapped_ellipsis_omits_spaces_hanging_before_a_wide_cluster() {
    let t = engine(VAR);
    // Qt 6.12.1 Text, one line with WordWrap and ElideRight.
    for (width, expected) in [(67, 59.125), (73, 64.484375)] {
        let l = t.layout(&request(
            "family:Google Sans Flex;size:24;weight:500",
            &format!("wrap:WordWrap;width:{width};elide:Right;max:1"),
            "abc 東京 東京",
        ));
        assert_eq!(l.size().w, expected, "{width}");
    }
}

#[test]
#[cfg(target_os = "linux")]
#[ignore = "needs DejaVu Sans as the Arabic fallback"]
fn elision_preserves_arabic_joining() {
    let t = engine(VAR);
    // Qt 6.12.1 Text.contentWidth. Disconnect after reh but keep the
    // medial form of beh even when the following alef is elided.
    for (mode, width, expected) in [
        ("Right", 32, 30.578125),
        ("Right", 50, 43.8125),
        ("Right", 67, 65.875),
        ("Right", 76, 73.1875),
        ("Left", 40, 38.953125),
        ("Middle", 53, 51.796875),
    ] {
        let l = t.layout(&request(
            "family:Google Sans Flex;size:24;weight:500",
            &format!("width:{width};elide:{mode}"),
            "مرحبا كيف حالك",
        ));
        assert_eq!(l.size().w, expected, "{mode} {width}");
    }
}
