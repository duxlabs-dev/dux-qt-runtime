//! The text of SVG pictures: outlines from the text engine in place of its elements. As in Qt, a text has one position
//! and a `tspan` only another look.
use crate::{host, worker};
use dux_scene::{FontSpec, Hinting, PathEl, Point};
use resvg::usvg::roxmltree::{Document, Node};
use std::fmt::Write as _;

/// Of all texts in one picture. The engine thread lays them out.
const MOST: usize = 16 << 10;

#[derive(Clone, Debug, PartialEq)]
struct Font {
    families: Vec<String>,
    size: f32,
    weight: u16,
    italic: bool,
}

struct Run {
    words: String,
    font: Font,
}

struct Drawn {
    outline: Vec<PathEl>,
    advance: f64,
    scale: f64,
}

/// The same picture with paths for its text, if it has any.
pub fn outlined(source: &str, doc: &Document<'_>) -> Option<String> {
    outlined_by(source, doc, |runs| worker::ask(move |engine| draw(engine, &runs)).flatten())
}

fn outlined_by(source: &str, doc: &Document<'_>, draw: impl FnOnce(Vec<Run>) -> Option<Vec<Drawn>>) -> Option<String> {
    if !source.contains("<text") {
        return None;
    }
    let texts: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("text") || is_svg(n, "text")).collect();
    let mut runs = Vec::new();
    for text in &texts {
        collect(*text, &mut runs);
    }
    if runs.iter().map(|r| r.words.len()).sum::<usize>() > MOST {
        return None;
    }
    let mut drawn = draw(runs)?.into_iter();
    let mut out = String::with_capacity(source.len() * 2);
    let mut done = 0;
    let root = doc.root_element().range().start;
    for text in texts {
        let range = text.range();
        // Of an entity, it stands in the declaration.
        if range.start < done.max(root) || !source[range.start..].starts_with("<text") {
            return None;
        }
        out += &source[done..range.start];
        write_text(source, text, &mut drawn, &mut out);
        done = range.end;
    }
    Some(out + &source[done..])
}

fn is_svg(node: &Node<'_, '_>, name: &str) -> bool {
    node.has_tag_name(("http://www.w3.org/2000/svg", name))
}

fn is_part(node: &Node<'_, '_>) -> bool {
    node.is_text() || ["tspan", "a"].iter().any(|name| node.has_tag_name(*name) || is_svg(node, name))
}

/// The pieces of text that are drawn, not those of a title in it.
fn pieces<'a, 'i>(text: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    let inside = move |n: &Node<'a, 'i>| n.ancestors().skip(1).take_while(|n| *n != text).all(|n| is_part(&n));
    text.descendants().filter(Node::is_text).filter(inside)
}

fn property<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    let style = node.attribute("style").unwrap_or_default();
    let mut declared = style.split(';').filter_map(|d| d.split_once(':')).filter(|(n, _)| n.trim() == name);
    declared.next_back().map(|(_, value)| value).or_else(|| node.attribute(name)).map(str::trim)
}

fn inherited<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    node.ancestors().find_map(|n| property(n, name).filter(|v| *v != "inherit"))
}

/// In Qt's units, 90 to the inch.
fn length(value: &str) -> Option<f32> {
    let value = value.trim();
    let end = value.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+')).unwrap_or(value.len());
    let unit = match value[end..].split([',', ' ']).next().unwrap_or_default() {
        "" | "px" => 1.,
        "pt" => 90. / 72.,
        "pc" => 90. / 6.,
        "in" => 90.,
        "cm" => 90. / 2.54,
        "mm" => 90. / 25.4,
        _ => return None,
    };
    Some(value[..end].parse::<f32>().ok()? * unit).filter(|v| v.is_finite())
}

fn font_size(value: &str) -> Option<f32> {
    let step = match value {
        "xx-small" => -3,
        "x-small" => -2,
        "small" => -1,
        "medium" => 0,
        "large" => 1,
        "x-large" => 2,
        "xx-large" => 3,
        _ => return length(value),
    };
    Some(12. * 1.2f32.powi(step))
}

impl Font {
    fn of(node: Node<'_, '_>) -> Self {
        let mut font = Self { families: Vec::new(), size: 9., weight: 400, italic: false };
        let from_the_root: Vec<_> = node.ancestors().collect();
        from_the_root.into_iter().rev().for_each(|n| font.take(n));
        font
    }

    fn take(&mut self, node: Node<'_, '_>) {
        if let Some(families) = property(node, "font-family") {
            self.families = families.split(',').map(|f| f.trim().trim_matches(['"', '\'']).to_owned()).collect();
        }
        if let Some(size) = property(node, "font-size").and_then(font_size) {
            self.size = size;
        }
        self.weight = match property(node, "font-weight") {
            Some("normal") => 400,
            Some("bold") => 700,
            Some(weight) => weight.parse().unwrap_or(self.weight),
            None => self.weight,
        };
        self.italic = match property(node, "font-style") {
            Some("normal") => false,
            Some("italic" | "oblique") => true,
            _ => self.italic,
        };
    }

    /// What to lay out, and what to scale it by. Qt cuts sizes to whole units, which small ones would vanish by.
    fn spec(&self) -> (FontSpec, f64) {
        let (pixel_size, scale) =
            if self.size < 8. { ((self.size * 64.).round(), 1. / 64.) } else { (self.size.floor(), 1.) };
        let spec = FontSpec {
            families: self.families.iter().map(|f| f.as_str().into()).collect(),
            pixel_size,
            weight: self.weight.clamp(1, 1000),
            italic: self.italic,
            hinting: Hinting::None,
            ..FontSpec::default()
        };
        (spec, scale)
    }
}

fn collect(text: Node<'_, '_>, runs: &mut Vec<Run>) {
    let space = ("http://www.w3.org/XML/1998/namespace", "space");
    let keep = text.ancestors().find_map(|n| n.attribute(space)) == Some("preserve");
    let first = runs.len();
    let mut after_space = true;
    for part in pieces(text) {
        let mut words = String::new();
        for c in part.text().unwrap_or_default().chars() {
            let c = if matches!(c, '\n' | '\r' | '\t') { ' ' } else { c };
            if keep || c != ' ' || !after_space {
                words.push(c);
            }
            after_space = c == ' ';
        }
        runs.push(Run { words, font: Font::of(part) });
    }
    if !keep && let Some(last) = runs[first..].iter_mut().rfind(|r| !r.words.is_empty()) {
        last.words.truncate(last.words.trim_end_matches(' ').len());
    }
}

fn draw(engine: &dux_engine::Engine, runs: &[Run]) -> Option<Vec<Drawn>> {
    let text = host::text(engine)?;
    let one = |run: &Run| {
        let (font, scale) = run.font.spec();
        if run.words.is_empty() || font.pixel_size <= 0. {
            return Drawn { outline: Vec::new(), advance: 0., scale };
        }
        Drawn { outline: text.outline(&run.words, &font).0, advance: text.advance(&run.words, &font) * scale, scale }
    };
    Some(runs.iter().map(one).collect())
}

fn write_text(source: &str, text: Node<'_, '_>, drawn: &mut impl Iterator<Item = Drawn>, out: &mut String) {
    let mut drawn = drawn.take(pieces(text).count()).collect::<Vec<_>>().into_iter();
    let width: f64 = drawn.as_slice().iter().map(|d| d.advance).sum();
    let at = |name| f64::from(text.attribute(name).and_then(length).unwrap_or_default());
    let shift = match inherited(text, "text-anchor") {
        Some("middle") => width / 2.,
        Some("end") => width,
        _ => 0.,
    };
    let mut pen = Point::new(at("x") - shift, at("y"));
    write_part(source, text, &mut drawn, &mut pen, out);
}

fn write_part(
    source: &str,
    node: Node<'_, '_>,
    drawn: &mut impl Iterator<Item = Drawn>,
    pen: &mut Point,
    out: &mut String,
) {
    if node.is_text() {
        let Some(run) = drawn.next() else { return };
        *out += "<path fill-rule=\"nonzero\" d=\"";
        write_path(&run, *pen, out);
        *out += "\"/>";
        pen.x += run.advance;
        return;
    }
    *out += "<g";
    // A prefix may be declared by the element that goes.
    for attribute in node.attributes().filter(|a| a.namespace().is_none()) {
        *out += " ";
        *out += &source[attribute.range()];
    }
    *out += ">";
    for child in node.children().filter(is_part) {
        write_part(source, child, drawn, pen, out);
    }
    *out += "</g>";
}

fn write_path(run: &Drawn, pen: Point, out: &mut String) {
    let mut add = |letter: char, points: &[Point]| {
        out.push(letter);
        for p in points {
            _ = write!(out, "{} {} ", (pen.x + p.x * run.scale) as f32, (pen.y + p.y * run.scale) as f32);
        }
    };
    for el in &run.outline {
        match *el {
            PathEl::Move(p) => add('M', &[p]),
            PathEl::Line(p) => add('L', &[p]),
            PathEl::Quad(a, p) => add('Q', &[a, p]),
            PathEl::Cubic(a, b, p) => add('C', &[a, b, p]),
            PathEl::Close => add('Z', &[]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a line of ten units for each letter.
    fn lines(picture: &str) -> Option<String> {
        let line = |run: Run| {
            let advance = 10. * run.words.chars().count() as f64;
            let outline = vec![PathEl::Move(Point::new(0., 0.)), PathEl::Line(Point::new(advance, 0.))];
            Drawn { outline, advance, scale: 1. }
        };
        let source = format!("<svg>{picture}</svg>");
        let doc = Document::parse_with_options(&source, options()).unwrap();
        let out = outlined_by(&source, &doc, |runs| Some(runs.into_iter().map(line).collect()))?;
        Some(out.replace("<path fill-rule=\"nonzero\" d=", "<path d="))
    }

    fn options<'a>() -> resvg::usvg::roxmltree::ParsingOptions<'a> {
        resvg::usvg::roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }
    }

    fn font(picture: &str) -> Font {
        let doc = Document::parse(picture).unwrap();
        Font::of(doc.descendants().find(|n| n.text() == Some("a") && n.is_text()).unwrap())
    }

    #[test]
    fn a_picture_without_text_asks_nothing() {
        let source = "<svg><title>text</title><path d='M0 0'/></svg>";
        let doc = Document::parse(source).unwrap();
        assert!(outlined_by(source, &doc, |_| unreachable!()).is_none());
    }

    #[test]
    fn a_text_becomes_paths_where_it_stood() {
        for (text, paths) in [
            ("<text x='5' y='7'>ab</text>", "<g x='5' y='7'><path d=\"M5 7 L25 7 \"/></g>"),
            (
                "<text x='50' text-anchor='middle'>ab</text>",
                "<g x='50' text-anchor='middle'><path d=\"M40 0 L60 0 \"/></g>",
            ),
            (
                "<text x='50' style='text-anchor:end'>ab</text>",
                "<g x='50' style='text-anchor:end'><path d=\"M30 0 L50 0 \"/></g>",
            ),
            ("<text>\n  a \n b  </text>", "<g><path d=\"M0 0 L30 0 \"/></g>"),
            ("<text xml:space='preserve'> a  </text>", "<g><path d=\"M0 0 L40 0 \"/></g>"),
            (
                "<text fill='red'>a<title>no</title><tspan fill='blue' x='9'>bc</tspan>d</text>",
                "<g fill='red'><path d=\"M0 0 L10 0 \"/><g fill='blue' x='9'><path d=\"M10 0 L30 0 \"/></g><path d=\"M30 0 L40 0 \"/></g>",
            ),
        ] {
            assert_eq!(lines(&format!("<a/>{text}<b/>")).unwrap(), format!("<svg><a/>{paths}<b/></svg>"), "{text}");
        }
    }

    #[test]
    fn a_text_that_stands_elsewhere_or_is_too_long_is_left_out() {
        let nothing = || Drawn { outline: Vec::new(), advance: 0., scale: 1. };
        let source = "<!DOCTYPE svg [<!ENTITY t \"<text>a</text>\">]><svg>&t;</svg>";
        let doc = Document::parse_with_options(source, options()).unwrap();
        assert!(outlined_by(source, &doc, |runs| Some(runs.iter().map(|_| nothing()).collect())).is_none());
        assert!(lines(&format!("<text>{}</text>", "a".repeat(MOST + 1))).is_none());
    }

    #[test]
    fn sizes_are_those_of_qt() {
        for (size, pixels) in [
            ("20", 20.),
            ("9.5", 9.),
            ("12.5px", 12.),
            ("15pt", 18.),
            ("10mm", 35.),
            ("small", 10.),
            ("x-large", 17.),
            ("2em", 9.),
            ("0.8", 0.796875),
        ] {
            let (spec, scale) = font(&format!("<text font-size='{size}'>a</text>")).spec();
            assert_eq!(f64::from(spec.pixel_size) * scale, pixels, "{size}");
        }
    }

    #[test]
    fn a_font_comes_from_all_around_it() {
        let found = font(
            "<svg font-family=\"'Some Serif', serif\" font-size='20'><g style='font-weight: 600; font-size: 30px'>
            <text font-style='italic' font-size='inherit'><tspan font-weight='bold'>a</tspan></text></g></svg>",
        );
        let families = vec!["Some Serif".to_owned(), "serif".to_owned()];
        assert_eq!(found, Font { families, size: 30., weight: 700, italic: true });
    }
}
