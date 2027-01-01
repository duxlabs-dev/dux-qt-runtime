//! A document as HTML, in the words `QTextDocument` writes, as recorded from it.

use std::fmt::Write;

use dux_engine::valuetype::logical_dpi;
use dux_scene::{Caps, Color, FontSpec, HAlign, LineHeight};

use super::{Block, Document, Image, Length, ListStyle, Look, Mark, Own, Rise, SizeBy, Stand, Table, is_code};

const HEAD: &str = "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.0//EN\" \"http://www.w3.org/TR/REC-html40/strict.dtd\">\n\
    <html><head><meta name=\"qrichtext\" content=\"1\" /><meta charset=\"utf-8\" /><style type=\"text/css\">\n\
    p, li { white-space: pre-wrap; }\nhr { height: 1px; border-width: 0; }\n\
    li.unchecked::marker { content: \"\\2610\"; }\nli.checked::marker { content: \"\\2612\"; }\n</style></head>";

struct Writer<'a> {
    doc: &'a Document,
    out: String,
    /// Those that are open, from the outside in, with how deep they are.
    lists: Vec<(usize, usize)>,
    /// Marks where what was cut out starts and ends.
    fragment: bool,
}

/// `points` is the size of the document's font if it was given in them.
pub fn html(doc: &Document, points: Option<f64>) -> String {
    let mut w = Writer::new(doc, false);
    let f = &doc.base;
    let size = points.map_or(format!("{}px", f.pixel_size), |p| format!("{p}pt"));
    let slant = if f.italic { "italic" } else { "normal" };
    // Nobody chose the application's own font.
    let family = if f.families.is_empty() { String::new() } else { format!(" font-family:{};", families(f)) };
    w.add(format_args!("<body style=\"{family} font-size:{size}; font-weight:{}; font-style:{slant};\">", f.weight));
    w.finish()
}

/// What was cut out of a document, for the clipboard.
pub fn fragment(doc: &Document) -> String {
    let mut w = Writer::new(doc, true);
    w.out += "<body>";
    w.finish()
}

impl<'a> Writer<'a> {
    fn new(doc: &'a Document, fragment: bool) -> Self {
        Self { doc, out: HEAD.into(), lists: Vec::new(), fragment }
    }

    fn add(&mut self, what: std::fmt::Arguments<'_>) {
        // Writing to a string never fails.
        let _ = self.out.write_fmt(what);
    }

    fn finish(mut self) -> String {
        self.flow(0..self.doc.blocks.len(), 0);
        self.out + "</body></html>"
    }

    /// Writes some of the blocks, with the tables among them from `tables` on.
    fn flow(&mut self, blocks: std::ops::Range<usize>, tables: usize) {
        let doc = self.doc;
        let table_at = |i| (tables..doc.tables.len()).find(|t| doc.tables[*t].blocks.start == i);
        let outer = std::mem::take(&mut self.lists);
        let mut after_table = false;
        let mut i = blocks.start;
        while i < blocks.end {
            if let Some(t) = table_at(i) {
                self.close_lists(0);
                self.table(t);
                i = doc.tables[t].blocks.end;
                after_table = true;
                continue;
            }
            let b = &doc.blocks[i];
            // An empty one beside a table is only there for the caret.
            let beside = std::mem::take(&mut after_table) || i + 1 < blocks.end && table_at(i + 1).is_some();
            if !(beside && b.text.is_empty() && !b.rule) {
                self.block(i, b);
            }
            i += 1;
        }
        self.close_lists(0);
        self.lists = outer;
    }

    fn close_lists(&mut self, to: usize) {
        for (list, _) in self.lists.drain(to..).rev() {
            let numbers = matches!(self.doc.lists[list].style, ListStyle::Numbers(..));
            self.out += if numbers { "</li></ol>" } else { "</li></ul>" };
        }
    }

    /// Opens the list of an item and closes others.
    fn enter_list(&mut self, list: usize, depth: usize) {
        if let Some(at) = self.lists.iter().position(|l| l.0 == list) {
            self.close_lists(at + 1);
            self.out += "</li>\n";
            return;
        }
        let around = self.lists.iter().take_while(|l| l.1 < depth).count();
        self.close_lists(around);
        self.lists.push((list, depth));
        let l = &self.doc.lists[list];
        self.out.push('\n');
        match &l.style {
            ListStyle::Mark(m) => {
                self.out += "<ul";
                self.out += match m {
                    Mark::Square => " type=\"square\"",
                    Mark::Circle => " type=\"circle\"",
                    _ => "",
                };
            }
            ListStyle::Numbers(style, _) => {
                self.out += "<ol";
                if *style != b'1' {
                    self.add(format_args!(" type=\"{}\"", *style as char));
                }
                if l.start != 1 {
                    self.add(format_args!(" start=\"{}\"", l.start));
                }
            }
        }
        self.add(format_args!(
            " style=\"margin-top: 0px; margin-bottom: 0px; margin-left: 0px; margin-right: 0px; \
             -qt-list-indent: {depth};\">\n"
        ));
    }

    fn block(&mut self, index: usize, b: &Block) {
        if let Some(item) = b.item {
            self.enter_list(item.list, b.depth);
        } else {
            self.close_lists(0);
            self.out.push('\n');
        }
        if b.rule {
            self.out += "<hr />";
            return;
        }
        let heading = ["p", "h1", "h2", "h3", "h4", "h5", "h6"][usize::from(b.heading.min(6))];
        let name = if b.item.is_some() {
            "li"
        } else if b.pre {
            "pre"
        } else {
            heading
        };
        self.out.push('<');
        self.out += name;
        match b.item.and_then(|i| i.task) {
            Some(true) => self.out += " class=\"checked\"",
            Some(false) => self.out += " class=\"unchecked\"",
            None => {}
        }
        self.align(b.align);
        self.out += " style=\"";
        if b.text.is_empty() {
            self.out += "-qt-paragraph-type:empty;";
        }
        let indent = if b.item.is_some() { 0 } else { b.depth };
        self.add(format_args!(
            " margin-top:{}px; margin-bottom:{}px; margin-left:{}px; margin-right:{}px; -qt-block-indent:{indent}; \
             text-indent:{}px;",
            b.top, b.bottom, b.left, b.right, b.first
        ));
        if let Some(h) = b.line_height {
            let percent = |k: f64| (k * 1e5).round() / 1e3;
            match h {
                LineHeight::Proportional(k) => self.add(format_args!(" line-height:{}%;", percent(k))),
                LineHeight::Minimum(n) => self.add(format_args!(" line-height:{n}px;")),
                LineHeight::Fixed(n) => self.add(format_args!(" line-height:{n}; -qt-line-height-type: fixed;")),
                LineHeight::Distance(n) => {
                    self.add(format_args!(" line-height:{n}; -qt-line-height-type: line-distance;"));
                }
            }
        }
        if let Some(look) = b.blank.as_ref().filter(|_| b.text.is_empty()) {
            let style = self.style(look);
            self.out += &style;
        }
        self.out += "\">";
        // Neither is there where a table starts or ends the document, as Qt has it.
        if self.fragment && index == 0 && !b.text.is_empty() {
            self.out += "<!--StartFragment-->";
        }
        self.text(b);
        if self.fragment && index + 1 == self.doc.blocks.len() {
            self.out += "<!--EndFragment-->";
        }
        if b.item.is_none() {
            self.add(format_args!("</{name}>"));
        }
    }

    fn align(&mut self, align: Option<HAlign>) {
        self.out += match align {
            Some(HAlign::Right) => " align=\"right\"",
            Some(HAlign::Center) => " align=\"center\"",
            Some(HAlign::Justify) => " align=\"justify\"",
            _ => "",
        };
    }

    fn text(&mut self, b: &Block) {
        if b.text.is_empty() {
            self.out += "<br />";
            return;
        }
        let mut names = b.names.iter().peekable();
        let mut at = 0;
        let end = (b.text.len()..b.text.len(), None);
        for (range, look) in b.spans.iter().map(|s| (s.range.clone(), Some(&s.look))).chain([end]) {
            // What is between spans, and then the span. A name goes ahead of what it is for.
            for (end, look) in [(range.start, None), (range.end, look)] {
                while let Some((to, name)) = names.next_if(|n| n.0 < end) {
                    self.run(b, at..*to, look);
                    self.add(format_args!("<a name=\"{}\"></a>", escaped(name)));
                    at = *to;
                }
                self.run(b, at..end, look);
                at = end;
            }
        }
    }

    fn run(&mut self, b: &Block, range: std::ops::Range<usize>, look: Option<&Look>) {
        if range.is_empty() {
            return;
        }
        let link = look.and_then(|l| l.link.as_ref());
        if let Some(to) = link {
            self.add(format_args!("<a href=\"{}\"", escaped(to)));
            if let Some(title) = look.and_then(|l| l.link_title.as_ref()) {
                self.add(format_args!(" title=\"{}\"", escaped(title)));
            }
            self.out.push('>');
        }
        let style = look.map(|l| self.style(l)).unwrap_or_default();
        let mut at = range.start;
        for image in b.images.iter().filter(|i| range.contains(&i.at)) {
            self.styled(&style, &b.text[at..image.at]);
            self.image(image);
            at = image.at + '\u{fffc}'.len_utf8();
        }
        self.styled(&style, &b.text[at..range.end]);
        if link.is_some() {
            self.out += "</a>";
        }
    }

    fn styled(&mut self, style: &str, text: &str) {
        if text.is_empty() {
            return;
        }
        let text = escaped(text).replace('\u{2028}', "<br />");
        if style.is_empty() {
            self.out += &text;
        } else {
            self.add(format_args!("<span style=\"{style}\">{text}</span>"));
        }
    }

    fn image(&mut self, i: &Image) {
        self.add(format_args!("<img src=\"{}\"", escaped(&i.source)));
        for (name, value) in [("alt", &i.alt), ("title", &i.title)] {
            if !value.is_empty() {
                self.add(format_args!(" {name}=\"{}\"", escaped(value)));
            }
        }
        for (name, size) in [("width", i.width), ("height", i.height)] {
            if let Some(n) = size {
                self.add(format_args!(" {name}=\"{n}\""));
            }
        }
        if i.stand != Stand::Bottom {
            self.add(format_args!(" style=\"vertical-align: {};\"", stand(i.stand)));
        }
        self.out += " />";
    }

    /// What differs from the document's own look. A fragment doesn't say what that is, so there it is also what the text
    /// has by itself, such as bold in text that is bold anyway.
    fn style(&self, l: &Look) -> String {
        let (f, base) = (&l.font, &self.doc.base);
        let own = if self.fragment { l.own } else { Own::default() };
        let mut out = String::new();
        let mut add = |what: std::fmt::Arguments<'_>| {
            let _ = out.write_fmt(what);
        };
        if f.families != base.families || own.families {
            add(format_args!(" font-family:{};", families(f)));
        }
        match l.size {
            SizeBy::Pixels => add(format_args!(" font-size:{}px;", f.pixel_size)),
            SizeBy::Points => add(format_args!(" font-size:{}pt;", f64::from(f.pixel_size) * 72.0 / logical_dpi())),
            SizeBy::Step(n) => {
                // Qt has no name for the least, and the one between small and large is that of the document.
                let name = ["", "small", "", "large", "x-large", "xx-large", "xx-large"][n];
                if !name.is_empty() {
                    add(format_args!(" font-size:{name};"));
                }
            }
            SizeBy::Base => {}
        }
        if f.weight != base.weight || own.weight && f.weight != 400 {
            add(format_args!(" font-weight:{};", f.weight));
        }
        if f.italic != base.italic || own.italic && f.italic {
            add(format_args!(" font-style:{};", if f.italic { "italic" } else { "normal" }));
        }
        let lines = |f: &FontSpec| [f.underline, f.overline, f.strikeout];
        let (on, around) = (lines(f), if self.fragment { lines(base) } else { [false; 3] });
        let by_itself = [own.underline, false, own.strikeout];
        if on != lines(base) || (0..3).any(|i| on[i] && by_itself[i]) {
            let names = [" underline", " overline", " line-through"];
            let on: String = (0..3).filter(|&i| on[i] && (by_itself[i] || !around[i])).map(|i| names[i]).collect();
            add(format_args!(" text-decoration:{};", if on.is_empty() { " none" } else { &on }));
        }
        if let Some(c) = l.color {
            add(format_args!(" color:{};", color(c)));
        }
        if let Some(c) = l.background {
            add(format_args!(" background-color:{};", color(c)));
        }
        if f.letter_spacing != base.letter_spacing {
            add(format_args!(" letter-spacing:{}px;", f.letter_spacing));
        }
        if f.word_spacing != base.word_spacing {
            add(format_args!(" word-spacing:{}px;", f.word_spacing));
        }
        if f.caps != base.caps {
            add(format_args!(
                "{}",
                match f.caps {
                    Caps::AllUppercase => " text-transform:uppercase;",
                    Caps::AllLowercase => " text-transform:lowercase;",
                    Caps::SmallCaps => " font-variant:small-caps;",
                    Caps::Mixed | Caps::Capitalize => " font-variant:normal; text-transform:none;",
                }
            ));
        }
        match l.rise {
            Rise::Super => add(format_args!(" vertical-align:super;")),
            Rise::Sub => add(format_args!(" vertical-align:sub;")),
            Rise::None => {}
        }
        out
    }

    fn table(&mut self, index: usize) {
        let doc = self.doc;
        let t: &Table = &doc.tables[index];
        self.add(format_args!("\n<table border=\"{}\" style=\"", t.border));
        if t.border_color != super::table::BORDER {
            self.add(format_args!(" border-color:{};", color(t.border_color)));
        }
        let [top, right, bottom, left] = t.margins;
        self.add(format_args!(
            " margin-top:{top}px; margin-bottom:{bottom}px; margin-left:{left}px; margin-right:{right}px;"
        ));
        if t.collapse {
            self.out += " border-collapse:collapse;";
        }
        self.out.push('"');
        self.align(t.align);
        self.width(t.width);
        self.add(format_args!(" cellspacing=\"{}\" cellpadding=\"{}\"", t.spacing, t.padding));
        if let Some(c) = t.background {
            self.add(format_args!(" bgcolor=\"{}\"", color(c)));
        }
        self.out.push('>');
        let mut told = vec![false; t.columns.len()];
        let mut cells = t.cells.iter().peekable();
        for row in 0..t.rows {
            self.out += "\n<tr>";
            while let Some(c) = cells.next_if(|c| c.row == row) {
                self.out += "\n<td";
                if c.columns == 1 && !std::mem::replace(&mut told[c.column], true) {
                    self.width(t.columns[c.column]);
                }
                if c.columns > 1 {
                    self.add(format_args!(" colspan=\"{}\"", c.columns));
                }
                if c.rows > 1 {
                    self.add(format_args!(" rowspan=\"{}\"", c.rows));
                }
                if let Some(c) = c.background {
                    self.add(format_args!(" bgcolor=\"{}\"", color(c)));
                }
                let mut style = c.stand.map_or(String::new(), |s| format!(" vertical-align:{};", stand(s)));
                for (name, side) in [("left", 3), ("right", 1), ("top", 0), ("bottom", 2)] {
                    if let Some(n) = c.padding[side] {
                        let _ = write!(style, " padding-{name}:{n};");
                    }
                }
                if !style.is_empty() {
                    self.add(format_args!(" style=\"{style}\""));
                }
                self.out.push('>');
                let only = &doc.blocks[c.blocks.start];
                if c.blocks.len() > 1 || !only.text.is_empty() || only.rule {
                    self.flow(c.blocks.clone(), index + 1);
                }
                self.out += "</td>";
            }
            self.out += "</tr>";
        }
        self.out += "</table>";
    }

    fn width(&mut self, w: Option<Length>) {
        match w {
            Some(Length::Pixels(n)) => self.add(format_args!(" width=\"{n}\"")),
            Some(Length::Part(n)) => self.add(format_args!(" width=\"{}%\"", n * 100.0)),
            None => {}
        }
    }
}

fn stand(s: Stand) -> &'static str {
    match s {
        Stand::Top => "top",
        Stand::Middle => "middle",
        Stand::Bottom => "bottom",
    }
}

fn families(f: &FontSpec) -> String {
    if is_code(&f.families) {
        return "'monospace'".into();
    }
    f.families.iter().map(|f| format!("'{}'", escaped(f))).collect::<Vec<_>>().join(",")
}

fn color(c: Color) -> String {
    let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8);
    if c.a >= 1.0 {
        return format!("#{r:02x}{g:02x}{b:02x}");
    }
    format!("rgba({r},{g},{b},{:.6})", c.a)
}

fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '&' => out += "&amp;",
            '"' => out += "&quot;",
            c => out.push(c),
        }
    }
    out
}

#[test]
fn points_come_back_on_every_platform() {
    let font = FontSpec { pixel_size: 13.0, ..FontSpec::default() };
    let usual = dux_engine::valuetype::logical_dpi();
    for dpi in [72.0, 96.0] {
        dux_engine::valuetype::set_logical_dpi(dpi);
        let read = super::html("<span style='font-size:12pt'>a</span>", &font, Color::BLACK);
        assert!(html(&read, None).contains("font-size:12pt;"), "{dpi}");
    }
    dux_engine::valuetype::set_logical_dpi(usual);
}
