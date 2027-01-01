//! Rich text: the HTML that `QTextDocument` reads, as it reads it.

use std::rc::Rc;

use dux_engine::{color, valuetype::pixels_per_point};
use dux_scene::{Caps, Color, FontSpec, HAlign, LineHeight};

use super::{
    Block, Builder, Document, Element, HEADINGS, INDENT, Image, ListStyle, Mark, Rise, SizeBy, Stand, Style, monospace,
    table, unescaped,
};

const BLOCKS: &str = " p div h1 h2 h3 h4 h5 h6 ul ol li pre blockquote center dl dt dd table tr td th caption address \
    body html ";

fn is_block(name: &str) -> bool {
    BLOCKS.contains(&format!(" {name} "))
}

pub(super) struct Tag {
    pub name: String,
    closing: bool,
    pub attributes: Vec<(String, String)>,
}

impl Tag {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| &**v)
    }

    /// Reads one after its `<`. Gives what follows its `>`.
    fn read(s: &str) -> Option<(Self, &str)> {
        let closing = s.starts_with('/');
        let mut s = s.strip_prefix('/').unwrap_or(s);
        let end = s.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(s.len());
        if !s.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        let name = s[..end].to_ascii_lowercase();
        s = &s[end..];
        let mut attributes = Vec::new();
        loop {
            s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if let Some(rest) = s.strip_prefix('>') {
                return Some((Self { name, closing, attributes }, rest));
            }
            let end = s.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))?;
            // A stray `=` is a name of its own.
            let end = end.max(s.chars().next()?.len_utf8());
            let key = s[..end].to_ascii_lowercase();
            s = s[end..].trim_start();
            let mut value = "";
            if let Some(v) = s.strip_prefix('=') {
                let v = v.trim_start();
                (value, s) = match v.chars().next()? {
                    q @ ('"' | '\'') => v[1..].split_once(q)?,
                    _ => v.split_at(v.find(|c: char| c.is_whitespace() || c == '>')?),
                };
            }
            attributes.push((key, unescaped(value)));
        }
    }
}

pub fn html(source: &str, font: &FontSpec, link_color: Color) -> Document {
    let mut b = Builder::new(font, link_color);
    let mut stack = Vec::new();
    read(&mut b, &mut stack, source);
    close(&mut b, &mut stack, 0);
    b.done()
}

pub(super) fn read(b: &mut Builder, stack: &mut Vec<Element>, source: &str) {
    let mut rest = source;
    while !rest.is_empty() {
        let end = rest.find('<').unwrap_or(rest.len());
        if end > 0 {
            b.text(&unescaped(&rest[..end]));
            rest = &rest[end..];
            continue;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, r)| r);
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            rest = rest.split_once('>').map_or("", |(_, r)| r);
        } else if let Some((tag, after)) = Tag::read(&rest[1..]) {
            rest = after;
            if matches!(&*tag.name, "script" | "style" | "title") && !tag.closing {
                let close = format!("</{}", tag.name);
                let at = rest.to_ascii_lowercase().find(&close).unwrap_or(rest.len());
                rest = rest[at..].split_once('>').map_or("", |(_, r)| r);
            } else {
                element(b, stack, &tag);
            }
        } else {
            b.text("<");
            rest = &rest[1..];
        }
    }
}

/// Closes elements down to and with the one at `from`.
fn close(b: &mut Builder, stack: &mut Vec<Element>, from: usize) {
    while stack.len() > from {
        let Some(e) = stack.pop() else { return };
        let outer = stack.last_mut();
        b.style = e.outer;
        match &*e.name {
            "td" | "th" => {
                b.end_cell();
                continue;
            }
            "tr" => {
                b.end_row();
                continue;
            }
            "table" => {
                b.end_table();
                continue;
            }
            _ => {}
        }
        if is_block(&e.name) {
            (b.style.first, b.style.line_height) = (0.0, None);
            if let Some(outer) = outer {
                outer.has_block = true;
            }
        }
        let list = if matches!(&*e.name, "ul" | "ol") { b.lists.pop() } else { None };
        // Text after a `div` goes on in its last line, if that is all it had: that's how Qt has it.
        if is_block(&e.name) && (e.name != "div" || e.has_block) {
            b.end(0.0);
            if b.blocks.len() > e.before.0 {
                // A list's last item may end with one of a list in it, which has no margin.
                let depth = b.depth() + 1;
                if b.blocks.last().is_none_or(|l| l.depth <= depth) {
                    b.margin_below(e.bottom);
                } else if let Some(list) = list.filter(|l| !l.bare) {
                    let own = |b: &&mut Block| b.item.is_some_and(|i| i.list == list.index);
                    if let Some(item) = b.blocks.iter_mut().rfind(own) {
                        item.bottom = item.bottom.max(e.bottom);
                    }
                }
            } else {
                b.top = e.before.1;
            }
        }
        if e.name == "li" {
            b.item = None;
        }
    }
}

fn element(b: &mut Builder, stack: &mut Vec<Element>, tag: &Tag) {
    let name = &*tag.name;
    if tag.closing {
        if let Some(at) = stack.iter().rposition(|e| e.name == name) {
            close(b, stack, at);
        }
        return;
    }
    match name {
        "br" if b.style.empty => return,
        "br" => return b.line_break(),
        "hr" => return b.rule(),
        "img" => {
            let size = |n| tag.get(n).and_then(length).filter(|n| *n > 0.0);
            let styled = declarations(tag).rfind(|d| d.0 == "vertical-align").map(|d| d.1);
            return b.image(Image {
                at: 0,
                source: tag.get("src").unwrap_or_default().into(),
                alt: tag.get("alt").unwrap_or_default().into(),
                title: tag.get("title").unwrap_or_default().into(),
                width: size("width"),
                height: size("height"),
                stand: stand(styled.as_deref().or(tag.get("align"))),
                room: Default::default(),
            });
        }
        "meta" => return b.by_qt |= tag.get("name") == Some("qrichtext"),
        _ => {}
    }
    // What this ends without a closing tag.
    let (ends, within): (&[&str], &[&str]) = match name {
        "li" => (&["li"], &["ul", "ol"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        "tr" => (&["tr"], &["table"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "table" => (&[], &[]),
        _ if is_block(name) => (&["p"], &["li", "td", "th", "blockquote", "div"]),
        _ => (&[], &[]),
    };
    let inner = stack.iter().rposition(|e| within.contains(&&*e.name)).map_or(0, |i| i + 1);
    if let Some(at) = stack[inner..].iter().position(|e| ends.contains(&&*e.name)) {
        close(b, stack, inner + at);
    }

    if matches!(name, "td" | "th") && !b.takes_cells() {
        return;
    }
    let named = tag.get("name").filter(|_| name == "a");
    b.names.extend(named.into_iter().chain(tag.get("id")).map(Rc::from));
    let outer = b.style.clone();
    let (mut top, mut bottom) = (0.0, 0.0);
    match name {
        "b" | "strong" => b.style.look.set_weight(700),
        "th" => {
            b.style.look.set_weight(700);
            b.style.align = Some(HAlign::Center);
        }
        "i" | "em" | "cite" | "var" | "address" | "dfn" => b.style.look.set_italic(true),
        "u" => b.style.look.set_underline(true),
        "s" | "del" => b.style.look.set_strikeout(true),
        "code" | "tt" | "kbd" | "samp" => b.monospace(),
        "big" => b.resize(3),
        "small" => b.resize(1),
        "sup" => b.style.look.rise = Rise::Super,
        "sub" => b.style.look.rise = Rise::Sub,
        "center" => b.style.align = Some(HAlign::Center),
        "p" => (top, bottom, b.style.keep) = (12.0, 12.0, b.style.keep || b.by_qt),
        "pre" => {
            (top, bottom) = (12.0, 12.0);
            b.monospace();
            (b.style.pre, b.style.keep) = (true, true);
        }
        "blockquote" => {
            (top, bottom) = (12.0, 12.0);
            b.style.left += INDENT;
            b.style.right += INDENT;
        }
        "dl" => (top, bottom) = (8.0, 8.0),
        "dd" => b.style.left += 30.0,
        "h1" | "h2" | "h3" | "h4" | "h5" => {
            let level = usize::from(name.as_bytes()[1] - b'0');
            (top, bottom) = HEADINGS[level - 1];
            b.heading(level);
        }
        "h6" => b.style.heading = 6,
        "li" => b.style.keep |= b.by_qt,
        "ul" | "ol" if b.lists.is_empty() => (top, bottom) = (12.0, 12.0),
        "a" => {
            if let Some(href) = tag.get("href") {
                b.link(href, tag.get("title").unwrap_or_default());
                b.style.look.set_underline(true);
            }
        }
        "font" => {
            if let Some(c) = tag.get("color").and_then(css_color) {
                b.style.look.color = Some(c);
            }
            if let Some(f) = tag.get("face") {
                b.set_families(f);
            }
            let size = tag.get("size").and_then(|v| {
                let n = v.trim().parse::<i32>().ok()?;
                usize::try_from(if v.trim().starts_with(['+', '-']) { n.saturating_add(2) } else { n - 1 }).ok()
            });
            if let Some(n) = size {
                b.resize(n.min(6));
            }
        }
        _ => {}
    }
    if let Some(a) = tag.get("align").and_then(alignment)
        && is_block(name)
        && !matches!(name, "table" | "tr")
    {
        b.style.align = Some(a);
    }
    if is_block(name) {
        // One that starts with another paragraph gives it these.
        if name == "li" || table::reads(name) || !b.due {
            (b.style.first, b.style.line_height) = (0.0, None);
        }
        if !matches!(name, "table" | "tr") {
            // Those of a cell's own aren't for text right in it.
            b.style.line_height = line_height(tag).or(b.style.line_height);
            let first = declarations(tag).rfind(|d| d.0 == "text-indent").and_then(|d| pixels(&d.1));
            b.style.first = first.unwrap_or(b.style.first);
        }
    }
    if table::reads(name) {
        b.style.block = b.style.look.clone();
        table::start(b, tag);
        stack.push(Element { name: name.into(), outer, bottom, before: (0, 0.0), has_block: false });
        return;
    }
    for (key, value) in declarations(tag) {
        css(b, &key, &value, &outer, &mut top, &mut bottom);
    }
    if matches!(name, "html" | "body") {
        b.follow_base();
    }
    if matches!(name, "ul" | "ol")
        && stack.last().is_some_and(|e| matches!(&*e.name, "ul" | "ol"))
        && let Some(l) = b.lists.last_mut()
    {
        l.bare = true;
    }
    let before = (b.blocks.len(), b.top);
    if is_block(name) {
        b.style.block = b.style.look.clone();
        b.end(top);
        b.due = true;
    }
    match name {
        "ul" => {
            let mark = match tag.get("type").unwrap_or_default() {
                "circle" => Mark::Circle,
                "square" => Mark::Square,
                _ => Mark::Disc,
            };
            b.start_list(ListStyle::Mark(mark), 1);
            deepen(b, tag);
        }
        "ol" => {
            let start = tag.get("start").and_then(|s| s.parse::<i32>().ok()?.try_into().ok()).unwrap_or(1);
            let style = tag.get("type").and_then(|t| t.bytes().next()).unwrap_or(b'1');
            b.start_list(ListStyle::Numbers(style, '.'), start);
            deepen(b, tag);
        }
        "li" => {
            b.item = b.next_item().map(|mut i| {
                i.task = match tag.get("class") {
                    Some("checked") => Some(true),
                    Some("unchecked") => Some(false),
                    _ => None,
                };
                i
            });
        }
        _ => {}
    }
    if b.style.empty && !outer.empty {
        b.block();
    }
    stack.push(Element { name: name.into(), outer, bottom, before, has_block: false });
}

/// Qt writes how deep a list is.
fn deepen(b: &mut Builder, tag: &Tag) {
    let depth = declarations(tag).find(|d| d.0 == "-qt-list-indent").and_then(|d| d.1.parse::<usize>().ok());
    if let (Some(l), Some(depth)) = (b.lists.last_mut(), depth) {
        l.depth = depth.clamp(1, 100);
    }
}

/// The `style` of an element, piece by piece.
pub(super) fn declarations(tag: &Tag) -> impl DoubleEndedIterator<Item = (String, String)> + '_ {
    let all = tag.get("style").unwrap_or_default().split(';').filter_map(|d| d.split_once(':'));
    all.map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
}

pub(super) fn stand(name: Option<&str>) -> Stand {
    match name {
        Some("top") => Stand::Top,
        Some("middle") => Stand::Middle,
        _ => Stand::Bottom,
    }
}

pub(super) fn alignment(s: &str) -> Option<HAlign> {
    Some(match s {
        "left" => HAlign::Left,
        "right" => HAlign::Right,
        "center" => HAlign::Center,
        "justify" => HAlign::Justify,
        _ => return None,
    })
}

fn families(s: &str) -> Vec<Rc<str>> {
    if s.trim().trim_matches(['\'', '"']) == "monospace" {
        return monospace();
    }
    s.split(',').map(|f| f.trim().trim_matches(['\'', '"'])).filter(|f| !f.is_empty()).map(Rc::from).collect()
}

pub(super) fn css_color(s: &str) -> Option<Color> {
    let s = s.trim();
    let Some(args) = s.strip_prefix("rgb").and_then(|s| s.trim_start_matches('a').strip_prefix('(')) else {
        return color::parse(s);
    };
    let n: Vec<f32> = args.trim_end_matches(')').split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
    let [r, g, b, rest @ ..] = &n[..] else { return None };
    let a = rest.first().map_or(1.0, |a| (a * 255.0).floor() / 255.0);
    Some(Color::rgba(r / 255.0, g / 255.0, b / 255.0, a))
}

/// A length in pixels.
pub(super) fn length(s: &str) -> Option<f64> {
    s.strip_suffix("px").unwrap_or(s).trim().parse().ok()
}

/// Qt knows points for font sizes only: a margin in them is none.
fn margin(s: &str) -> Option<f64> {
    if s.ends_with("pt") { Some(0.0) } else { length(s) }
}

/// Where Qt takes nothing but pixels.
fn pixels(s: &str) -> Option<f64> {
    s.strip_suffix("px")?.trim().parse().ok()
}

/// Without a type, pixels are the least a line has.
fn line_height(tag: &Tag) -> Option<LineHeight> {
    let of = |name| declarations(tag).rfind(|d| d.0 == name).map(|d| d.1);
    let value = of("line-height")?;
    let number = |s: &str| s.trim().parse::<f64>().ok();
    let n = number(value.trim_end_matches("px").trim_end_matches('%'))?;
    Some(match of("-qt-line-height-type").as_deref() {
        Some("proportional") => LineHeight::Proportional(n / 100.0),
        Some("fixed") => LineHeight::Fixed(n),
        Some("minimum") => LineHeight::Minimum(n),
        Some("line-distance") => LineHeight::Distance(n),
        _ if value.ends_with("px") => LineHeight::Minimum(n),
        _ if value.ends_with('%') => LineHeight::Proportional(n / 100.0),
        _ => LineHeight::Proportional(n),
    })
}

impl Builder {
    fn set_families(&mut self, names: &str) {
        let names = families(names);
        if !names.is_empty() {
            self.style.look.set_families(names);
        }
    }

    /// A whole document begins with the font it had. Where that is the one here, its text follows that.
    fn follow_base(&mut self) {
        let (f, base, own) = (&self.style.look.font, &self.base, &mut self.style.look.own);
        own.families &= f.families != base.families;
        own.weight &= f.weight != base.weight;
        own.italic &= f.italic != base.italic;
        own.underline &= f.underline != base.underline;
        own.strikeout &= f.strikeout != base.strikeout;
    }
}

fn css(b: &mut Builder, key: &str, value: &str, outer: &Style, top: &mut f64, bottom: &mut f64) {
    match key {
        "color" => b.style.look.color = css_color(value).or(b.style.look.color),
        "background" | "background-color" => b.style.look.background = css_color(value).or(b.style.look.background),
        "font-family" => b.set_families(value),
        "font-size" => {
            if let Some(step) = ["", "small", "medium", "large", "x-large", "xx-large"].iter().position(|n| *n == value)
                && step > 0
            {
                b.resize(step);
            } else {
                let (n, by) = match value.strip_suffix("pt") {
                    Some(n) => (n.trim().parse().ok().map(|n: f32| n * pixels_per_point()), SizeBy::Points),
                    None => (length(value).map(|n| n as f32), SizeBy::Pixels),
                };
                if let Some(n) = n.filter(|n| *n > 0.0) {
                    (b.style.look.font.pixel_size, b.style.look.size) = (n, by);
                }
            }
        }
        "font-weight" => match value {
            "bold" => b.style.look.set_weight(700),
            "normal" => b.style.look.set_weight(400),
            n => n.parse().into_iter().for_each(|n| b.style.look.set_weight(n)),
        },
        "font-style" => match value {
            "italic" | "oblique" => b.style.look.set_italic(true),
            "normal" => b.style.look.set_italic(false),
            _ => {}
        },
        "text-decoration" => {
            let look = &mut b.style.look;
            for word in value.split_whitespace() {
                match word {
                    "underline" => look.set_underline(true),
                    "overline" => look.font.overline = true,
                    "line-through" => look.set_strikeout(true),
                    "none" => {
                        look.set_underline(false);
                        look.font.overline = false;
                        look.set_strikeout(false);
                    }
                    _ => {}
                }
            }
        }
        "letter-spacing" => {
            let em = |s: &str| Some(s.strip_suffix("em")?.trim().parse::<f32>().ok()? * b.style.look.font.pixel_size);
            if let Some(n) = pixels(value).map(|n| n as f32).or_else(|| em(value)) {
                b.style.look.font.letter_spacing = n;
            }
        }
        "word-spacing" => {
            if let Some(n) = pixels(value) {
                b.style.look.font.word_spacing = n as f32;
            }
        }
        "text-transform" => {
            b.style.look.font.caps = match value {
                "uppercase" => Caps::AllUppercase,
                "lowercase" => Caps::AllLowercase,
                "none" => Caps::Mixed,
                _ => b.style.look.font.caps,
            }
        }
        "font-variant" => {
            b.style.look.font.caps = match value {
                "small-caps" => Caps::SmallCaps,
                "normal" => Caps::Mixed,
                _ => b.style.look.font.caps,
            }
        }
        // Qt only knows `justify` as an attribute.
        "text-align" if value != "justify" => b.style.align = alignment(value).or(b.style.align),
        "vertical-align" => {
            b.style.look.rise = match value {
                "super" => Rise::Super,
                "sub" => Rise::Sub,
                _ => Rise::None,
            }
        }
        "white-space" => {
            (b.style.pre, b.style.keep) = (matches!(value, "pre" | "nowrap"), matches!(value, "pre" | "pre-wrap"));
        }
        "margin" => {
            if let Some(n) = margin(value) {
                (*top, *bottom, b.style.left, b.style.right) = (n, n, outer.left + n, outer.right + n);
            }
        }
        "-qt-block-indent" => b.style.indent = value.parse::<usize>().unwrap_or(0).min(100),
        "-qt-paragraph-type" => b.style.empty = value == "empty",
        "margin-top" => *top = margin(value).unwrap_or(*top),
        "margin-bottom" => *bottom = margin(value).unwrap_or(*bottom),
        "margin-left" => b.style.left = margin(value).map_or(b.style.left, |n| outer.left + n),
        "margin-right" => b.style.right = margin(value).map_or(b.style.right, |n| outer.right + n),
        _ => {}
    }
}
