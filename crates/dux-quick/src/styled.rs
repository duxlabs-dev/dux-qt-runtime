//! `Text.StyledText`: a few tags of HTML, turned into one text with spans. What isn't in Qt's documentation (where lines
//! break, how lists are indented, what an unknown entity gives) is as recorded from it.

use std::rc::Rc;

use dux_engine::color;
use dux_scene::{Color, FontSpec, Size, TextSpan};

use crate::entities::ENTITIES;
use crate::rich::{Stand, monospace};

#[derive(Debug, Default)]
pub struct Document {
    pub text: String,
    /// Only of what differs from the text's own font and colour.
    pub spans: Vec<TextSpan>,
    pub images: Vec<Image>,
    pub warnings: Vec<&'static str>,
}

#[derive(Debug)]
pub struct Image {
    /// The span that keeps room for it.
    pub span: usize,
    pub source: String,
    /// Not that of the picture itself.
    pub size: Option<Size>,
    pub stand: Stand,
}

/// By `size`, from 1 to 7.
pub(crate) const SIZES: [f32; 7] = [0.7, 0.8, 1.0, 1.2, 1.5, 2.0, 2.4];
/// Of `h1` to `h6`.
const HEADINGS: [f32; 6] = [2.0, 1.5, 1.2, 1.0, 0.8, 0.7];

#[derive(Clone, PartialEq)]
struct Style {
    font: FontSpec,
    color: Option<Color>,
    link: Option<Rc<str>>,
    pre: bool,
}

struct List {
    /// The next item's number, and how it is written. `None` for a bullet.
    number: Option<(usize, u8)>,
    bullet: char,
}

struct Parser<'a> {
    doc: Document,
    base: &'a FontSpec,
    link_color: Color,
    style: Style,
    stack: Vec<Style>,
    lists: Vec<List>,
    /// A space here would follow another or start a line.
    blank: bool,
    /// Right after a line break that a block made.
    fresh: bool,
    /// Anything came yet, if only a space.
    begun: bool,
}

pub fn parse(input: &str, font: &FontSpec, link_color: Color) -> Document {
    let mut p = Parser {
        doc: Document::default(),
        base: font,
        link_color,
        style: Style { font: font.clone(), color: None, link: None, pre: false },
        stack: Vec::new(),
        lists: Vec::new(),
        blank: true,
        fresh: false,
        begun: false,
    };
    let mut rest = input;
    loop {
        let end = rest.find('<').unwrap_or(rest.len());
        p.text(&rest[..end]);
        let Some(tag) = rest.get(end + 1..) else { break };
        let Some(end) = tag_end(tag) else { break };
        p.tag(tag[..end].trim());
        rest = &tag[end + 1..];
    }
    if p.doc.text.ends_with(' ') && !p.style.pre {
        p.doc.text.pop();
        let end = p.doc.text.len();
        p.doc.spans.iter_mut().for_each(|s| s.range.end = s.range.end.min(end));
        p.doc.spans.retain(|s| !s.range.is_empty());
    }
    p.doc
}

/// Where the tag closes. A `>` in quotes doesn't count.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    tag.bytes().position(|b| {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if q == b => quote = None,
            _ => {}
        }
        quote.is_none() && b == b'>'
    })
}

/// The values in quotes. Others are ignored, as Qt does.
fn attributes(mut s: &str) -> Vec<(String, &str)> {
    let mut out = Vec::new();
    while let Some((name, after)) = s.split_once('=') {
        let after = after.trim_start();
        let Some(quote) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            s = after.split_once(char::is_whitespace).map_or("", |(_, rest)| rest);
            continue;
        };
        let Some((value, rest)) = after[1..].split_once(quote) else { break };
        let name = name.trim().rsplit(char::is_whitespace).next().unwrap_or_default();
        out.push((name.to_ascii_lowercase(), value));
        s = rest;
    }
    out
}

/// What an entity stands for, by what is between `&` and `;`.
pub fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let code = match n.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => n.parse(),
        };
        return char::from_u32(code.ok()?).filter(|c| *c != '\0');
    }
    ENTITIES.binary_search_by_key(&name, |(n, _)| n).ok().map(|i| ENTITIES[i].1)
}

/// `Text.AutoText`'s choice: whether the first line looks like it has markup.
pub fn is_markup(text: &str) -> bool {
    const TAGS: &str = " a address b big blockquote body br caption center cite code dd del dfn div dl dt em font h1 h2 \
        h3 h4 h5 h6 head hr html i img kbd li link meta nobr ol p pre qt s samp script small span strong style sub sup \
        table tbody td tfoot th thead title tr tt u ul var ";
    let line = &text[..text.find('\n').unwrap_or(text.len())];
    let Some(open) = line.find('<') else { return line.contains("&lt;") };
    if line[..open].contains("&lt;") {
        return true;
    }
    let after = &text[open + 1..];
    if after.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("!doctype")) {
        return true;
    }
    let Some(close) = after.find('>') else { return false };
    let tag = &after[..close];
    let tag = tag.strip_suffix('/').unwrap_or(tag);
    let name = tag.split(char::is_whitespace).next().unwrap_or_default();
    let known = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric());
    known && TAGS.contains(&format!(" {} ", name.to_ascii_lowercase()))
}

/// 1, 2, 3 as `a`, `b`, `c` and so on to `aa`.
fn letters(mut n: usize) -> String {
    let mut out = Vec::new();
    while n > 0 {
        out.push(b'a' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    out.iter().rev().map(|b| char::from(*b)).collect()
}

fn roman(mut n: usize) -> String {
    const PARTS: [(usize, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (value, s) in PARTS {
        while n >= value {
            out += s;
            n -= value;
        }
    }
    out
}

/// A list item's number in the style HTML's `type` names.
pub fn number(n: usize, style: u8) -> String {
    match style {
        b'a' => letters(n),
        b'A' => letters(n).to_uppercase(),
        // As far as Qt writes them.
        b'i' | b'I' if n >= 5000 => "?".into(),
        b'i' => roman(n),
        b'I' => roman(n).to_uppercase(),
        _ => n.to_string(),
    }
}

impl Parser<'_> {
    fn push(&mut self, text: &str, object: Option<Size>) {
        let start = self.doc.text.len();
        self.doc.text.push_str(text);
        let (range, s) = (start..self.doc.text.len(), &self.style);
        if object.is_none() && s.font == *self.base && s.color.is_none() && s.link.is_none() {
            return;
        }
        if let Some(last) = self.doc.spans.last_mut()
            && last.range.end == start
            && object.is_none()
            && last.object.is_none()
            && (&last.font, last.color, &last.link) == (&s.font, s.color, &s.link)
        {
            last.range.end = range.end;
            return;
        }
        self.doc.spans.push(TextSpan {
            range,
            font: s.font.clone(),
            color: s.color,
            background: None,
            link: s.link.clone(),
            rise: 0.0,
            object,
        });
    }

    fn newline(&mut self) {
        self.push("\n", None);
        (self.blank, self.fresh) = (true, true);
    }

    /// Starts a line for a block, unless one just started.
    fn block(&mut self) {
        if self.begun && !self.fresh {
            self.newline();
        }
    }

    fn text(&mut self, mut raw: &str) {
        let mut out = String::with_capacity(raw.len());
        while let Some(c) = raw.chars().next() {
            let after = &raw[c.len_utf8()..];
            raw = after;
            self.begun = true;
            if self.style.pre && c.is_whitespace() {
                // They neither break the line nor get lost at its end.
                out.push(if c == '\n' { c } else { '\u{a0}' });
                (self.blank, self.fresh) = (c == '\n', false);
                continue;
            }
            // Also one that isn't to break, unless it is written as an entity.
            if c.is_whitespace() {
                if !self.blank {
                    out.push(' ');
                }
                // Even a space that is dropped makes the next block start another line.
                (self.blank, self.fresh) = (true, false);
                continue;
            }
            (self.blank, self.fresh) = (false, false);
            if c != '&' {
                out.push(c);
                continue;
            }
            match after.find(|c: char| c == ';' || c.is_whitespace()) {
                Some(end) if after[end..].starts_with(';') => {
                    out.extend(entity(&after[..end]));
                    raw = &after[end + 1..];
                }
                Some(_) => out.push('&'),
                // Nothing closes it, and Qt drops what follows.
                None => break,
            }
        }
        if !out.is_empty() {
            self.push(&out, None);
        }
    }

    fn open(&mut self, f: impl FnOnce(&mut Style)) {
        self.stack.push(self.style.clone());
        f(&mut self.style);
    }

    /// Ends the last tag that changed the style, whichever it was.
    fn close(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.style = s;
        }
    }

    fn scaled(&self, by: f32) -> f32 {
        (self.base.pixel_size * by).round()
    }

    fn tag(&mut self, tag: &str) {
        let closing = tag.starts_with('/');
        let tag = tag.trim_start_matches('/');
        let name = &tag[..tag.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(tag.len())];
        let given = attributes(&tag[name.len()..]);
        let attribute = |n: &str| given.iter().find(|(k, _)| k == n).map(|(_, v)| *v);
        match (&*name.to_ascii_lowercase(), closing) {
            ("br", false) => {
                self.newline();
                self.fresh = false;
            }
            ("p", false) => self.block(),
            ("p", true) => self.newline(),
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                let size = self.scaled(HEADINGS[usize::from(name.as_bytes()[1] - b'1')]);
                self.open(|s| (s.font.pixel_size, s.font.weight) = (size, 700));
                self.block();
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                self.close();
                self.newline();
            }
            ("b" | "strong", false) => self.open(|s| s.font.weight = 700),
            ("i", false) => self.open(|s| s.font.italic = true),
            ("u", false) => self.open(|s| s.font.underline = true),
            ("s" | "del", false) => self.open(|s| s.font.strikeout = true),
            ("font", false) => {
                let size = attribute("size").and_then(|v| {
                    let n = v.trim().parse::<i32>().ok()?;
                    let n = if v.trim().starts_with(['+', '-']) { n + 3 } else { n };
                    Some(self.scaled(*SIZES.get(usize::try_from(n - 1).ok()?)?))
                });
                let color = attribute("color").and_then(color::parse);
                self.open(|s| {
                    s.font.pixel_size = size.unwrap_or(s.font.pixel_size);
                    s.color = color.or(s.color);
                });
            }
            ("a", false) => {
                let (href, color) = (attribute("href").map(unescaped), self.link_color);
                self.open(|s| {
                    if let Some(href) = href {
                        s.link = Some(href.into());
                        s.font.underline = true;
                        s.color = Some(color);
                    }
                });
            }
            ("b" | "strong" | "i" | "u" | "s" | "del" | "font" | "a", true) => self.close(),
            ("ul", false) => {
                let bullet = if attribute("type") == Some("square") { '\u{25a1}' } else { '•' };
                self.lists.push(List { number: None, bullet });
            }
            ("ol", false) => {
                let style = attribute("type").and_then(|t| t.bytes().next()).unwrap_or(b'1');
                self.lists.push(List { number: Some((1, style)), bullet: '•' });
            }
            ("ul" | "ol", true) => {
                self.lists.pop();
                if !self.fresh {
                    self.newline();
                }
            }
            ("li", false) => {
                self.block();
                let depth = self.lists.len();
                if let Some(l) = self.lists.last_mut() {
                    let mark = match &mut l.number {
                        Some((n, style)) => {
                            *n += 1;
                            format!("{}.", number(*n - 1, *style))
                        }
                        None => l.bullet.to_string(),
                    };
                    self.push(&format!("{}{mark}\u{a0}\u{a0}", "\u{a0}".repeat(6 * depth)), None);
                    (self.begun, self.fresh) = (true, false);
                }
            }
            ("pre", false) => {
                self.block();
                self.open(|s| {
                    s.pre = true;
                    s.font.families = monospace();
                });
            }
            ("pre", true) => {
                self.close();
                self.newline();
            }
            ("img", false) => {
                let source = attribute("src").map(unescaped).filter(|s| !s.is_empty());
                let mut size = |n, warning| {
                    let n = attribute(n)?.trim().parse::<u32>().ok();
                    if n.is_none() {
                        self.doc.warnings.push(warning);
                    }
                    n.map(f64::from)
                };
                let width = size("width", "Invalid width provided for <img>");
                let height = size("height", "Invalid height provided for <img>");
                let Some(source) = source else {
                    self.doc.warnings.push("StyledText - Invalid base url in img tag");
                    return;
                };
                // Qt goes by a size only if it has both.
                let size = width.zip(height).filter(|(w, h)| *w > 0.0 && *h > 0.0).map(|(w, h)| Size::new(w, h));
                let stand = match attribute("align") {
                    Some("top") => Stand::Top,
                    Some("middle") => Stand::Middle,
                    _ => Stand::Bottom,
                };
                self.push("\u{fffc}", Some(Size::default()));
                (self.begun, self.blank, self.fresh) = (true, false, false);
                self.doc.images.push(Image { span: self.doc.spans.len() - 1, source, size, stand });
            }
            // Qt passes over tags it doesn't know and keeps what is in them.
            _ => {}
        }
    }
}

/// Text with its entities replaced. An unknown one stays as it is written.
pub(crate) fn unescaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut parts = s.split('&');
    out += parts.next().unwrap_or_default();
    for p in parts {
        match p.split_once(';').and_then(|(name, rest)| Some((entity(name)?, rest))) {
            Some((c, rest)) => {
                out.push(c);
                out += rest;
            }
            None => {
                out.push('&');
                out += p;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> String {
        parse(s, &FontSpec::default(), Color::BLACK).text.replace('\u{a0}', "_")
    }

    #[test]
    fn line_breaks() {
        for (input, want) in [
            ("a <b> b</b>\n c ", "a b c"),
            ("<p>x</p><p>y</p>", "x\ny\n"),
            ("<p>x</p> <p>y</p>", "x\n\ny\n"),
            ("x<p>y</p>z", "x\ny\nz"),
            ("<p></p>x", "\nx"),
            ("x<br><br>y", "x\n\ny"),
            ("<p>x<br></p>y", "x\n\ny"),
            ("<p><h1>x</h1></p>", "x\n\n"),
            ("<ul></ul>x", "\nx"),
            ("<ul><li>x</li><li>y</li></ul>", "______•__x\n______•__y\n"),
            ("y<br><ul><li>x</li></ul>", "y\n\n______•__x\n"),
            ("<ol type='i'><li>a<li>b</ol>", "______i.__a\n______ii.__b\n"),
            ("<pre>a  b\nc</pre>", "a__b\nc\n"),
        ] {
            assert_eq!(text(input), want, "{input}");
        }
    }

    #[test]
    fn entities() {
        for (input, want) in [
            ("AT&T x", "AT&T x"),
            ("a & b", "a & b"),
            ("Q&A", "Q"),
            ("&lt;b&gt;&amp;lt;", "<b>&lt;"),
            ("&#65;&#x42;&hellip;", "AB…"),
            ("x&unknown;y", "xy"),
            ("a <3 b", "a"),
        ] {
            assert_eq!(text(input), want, "{input}");
        }
        assert!(ENTITIES.is_sorted_by_key(|(n, _)| n));
    }

    #[test]
    fn styles() {
        let font = FontSpec { pixel_size: 13.0, ..FontSpec::default() };
        let d = parse("a<h3>b</h3><a href='q?a&amp;b'>l</a><font size='7' color='red'>f</font>", &font, Color::BLACK);
        let s: Vec<_> = d.spans.iter().map(|s| (&d.text[s.range.clone()], s.font.pixel_size, s.font.weight)).collect();
        assert_eq!(s, [("\nb", 16.0, 700), ("l", 13.0, 400), ("f", 31.0, 400)]);
        assert_eq!(d.spans[1].link.as_deref(), Some("q?a&b"));
        assert_eq!(d.spans[2].color, color::parse("red"));
    }

    #[test]
    fn what_looks_like_markup() {
        let yes = ["a &lt; b", "<b>x</b>", "a <b>x</b>", "<br/>", "<b\n>x", "<P align=left>x", "<a href='x'>l</a>"];
        let no =
            ["a &amp; b", "<x>y</x>", "<foo", "a\n<b>x</b>", "< b>x</b>", "</b>x", "a<b", "<foo><b>x</b>", "a < b > c"];
        for s in yes {
            assert!(is_markup(s), "{s}");
        }
        for s in no {
            assert!(!is_markup(s), "{s}");
        }
    }
}
