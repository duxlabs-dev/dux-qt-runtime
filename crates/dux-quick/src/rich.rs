//! `Text.RichText` and `Text.MarkdownText`: paragraphs with spans, and tables of them, as `QTextDocument` reads them.
//!
//! Style sheets are passed over; the `style` of an element is not.

mod again;
mod blocks;
mod difference;
mod edit;
mod grid;
mod html;
mod markdown;
mod place;
mod table;
mod write_html;
mod write_markdown;

use std::ops::Range;
use std::rc::Rc;

use dux_scene::{Color, FontSpec, HAlign, LineHeight, Size};

pub use again::{Done, place_again, replace};
pub use blocks::Blocks;
pub use difference::Difference;
pub use edit::{AFTER_TABLE, CELL, is_break};
pub use html::html;
pub use markdown::{markdown, paragraph_gap};
pub use place::{Far, Page, Part, Setting, Shape, make_room, paint, place};
pub use write_html::{fragment, html as to_html};
pub use write_markdown::markdown as to_markdown;

use crate::styled::{SIZES, number, unescaped};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    /// Those in tables too, cell by cell. An empty one is before a table that starts the text or a cell, and after
    /// each table.
    pub blocks: Blocks,
    /// Outer ones before those in them.
    pub tables: Vec<Rc<Table>>,
    pub lists: Vec<List>,
    /// The font of what has none of its own.
    pub base: Rc<FontSpec>,
    pub places: edit::Places,
}

/// How text looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub font: FontSpec,
    pub size: SizeBy,
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub link: Option<Rc<str>>,
    pub link_title: Option<Rc<str>>,
    pub rise: Rise,
    /// What of the font isn't just that of the text around.
    pub own: Own,
}

/// The parts of a font that a format gave. They stay when the text around gets the same, and can be told from it then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub families: bool,
    pub weight: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

/// What a font's size was given by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SizeBy {
    /// It is that of the text around.
    #[default]
    Base,
    /// A part of that: one of [`SIZES`].
    Step(usize),
    Pixels,
    Points,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rise {
    #[default]
    None,
    Super,
    Sub,
}

impl Look {
    pub fn plain(base: &FontSpec) -> Self {
        Self { font: base.clone(), ..Self::default() }
    }

    fn set_families(&mut self, to: Vec<Rc<str>>) {
        (self.font.families, self.own.families) = (to, true);
    }

    fn set_weight(&mut self, to: u16) {
        (self.font.weight, self.own.weight) = (to, true);
    }

    fn set_italic(&mut self, on: bool) {
        (self.font.italic, self.own.italic) = (on, true);
    }

    fn set_underline(&mut self, on: bool) {
        (self.font.underline, self.own.underline) = (on, true);
    }

    fn set_strikeout(&mut self, on: bool) {
        (self.font.strikeout, self.own.strikeout) = (on, true);
    }
}

/// Text that doesn't look like the rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub look: Rc<Look>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub style: ListStyle,
    /// The first item's number.
    pub start: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ListStyle {
    Mark(Mark),
    /// How the numbers are written, and what follows them.
    Numbers(u8, char),
}

/// What makes a block a list's item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub list: usize,
    /// Whether it's done, for a task.
    pub task: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Code {
    /// Between fences, with the name of its language.
    Fenced(Rc<str>),
    Indented,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub text: String,
    /// In order, without overlaps.
    pub spans: Vec<Span>,
    /// How it looks while it is empty, unless plain.
    pub blank: Option<Rc<Look>>,
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
    /// How many lists it is in, or indented as if.
    pub depth: usize,
    pub item: Option<Item>,
    /// `h1` to `h6`, or 0.
    pub heading: u8,
    /// How many quotes it is in, of Markdown.
    pub quote: usize,
    pub code: Option<Code>,
    pub align: Option<HAlign>,
    /// How far in the first line starts.
    pub first: f64,
    pub line_height: Option<LineHeight>,
    /// Lines only break where the text says so.
    pub pre: bool,
    /// A line across, without text.
    pub rule: bool,
    pub images: Vec<Image>,
    /// What places in the text are called, for links to them.
    pub names: Vec<(usize, Rc<str>)>,
}

/// It stands for a character of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub at: usize,
    pub source: String,
    /// What it shows, for who can't see it.
    pub alt: String,
    pub title: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub stand: Stand,
    /// The room it takes, and by how much it is above the line.
    pub room: (Size, f32),
}

/// How a picture stands in its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Bottom,
    Middle,
    Top,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Pixels(f64),
    /// Of the room, from 0 to 1.
    Part(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub blocks: Range<usize>,
    /// In reading order, without gaps.
    pub cells: Vec<Cell>,
    pub rows: usize,
    /// How wide each column is to be.
    pub columns: Vec<Option<Length>>,
    pub width: Option<Length>,
    /// At least.
    pub height: f64,
    pub border: f64,
    pub border_color: Color,
    /// Cells share their borders.
    pub collapse: bool,
    pub spacing: f64,
    pub padding: f64,
    /// Top, right, bottom and left.
    pub margins: [f64; 4],
    pub align: Option<HAlign>,
    pub background: Option<Color>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub blocks: Range<usize>,
    pub row: usize,
    pub column: usize,
    /// How many it covers.
    pub rows: usize,
    pub columns: usize,
    /// What it has instead of the table's: top, right, bottom and left.
    pub padding: [Option<f64>; 4],
    pub background: Option<Color>,
    pub stand: Option<Stand>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Disc,
    Circle,
    Square,
    /// A number, or the box of a task.
    Text(String),
}

/// The system's fixed font, for code.
const FIXED: &str = if cfg!(target_os = "macos") { "Menlo" } else { "monospace" };

/// Pixels a list is indented by.
const INDENT: f64 = 40.0;
/// Above and below `h1` to `h5`.
const HEADINGS: [(f64, f64); 5] = [(18.0, 12.0), (16.0, 12.0), (14.0, 12.0), (12.0, 12.0), (12.0, 4.0)];

#[derive(Clone, PartialEq)]
struct Style {
    look: Look,
    /// That of the paragraph, without what is only around some of its text.
    block: Look,
    left: f64,
    right: f64,
    align: Option<HAlign>,
    /// Of the element's own paragraph: neither goes for one in it.
    first: f64,
    line_height: Option<LineHeight>,
    /// Lines only break where the text says so.
    pre: bool,
    /// Spaces don't run together, and line breaks count.
    keep: bool,
    heading: u8,
    quote: usize,
    code: Option<Code>,
    /// By as many lists, without being in them.
    indent: usize,
    /// Qt says that the block has no text, though it writes a line break in it.
    empty: bool,
}

/// A list being read.
struct OpenList {
    index: usize,
    /// How many items it has.
    items: usize,
    depth: usize,
    /// The last thing in it is a list that no item holds.
    bare: bool,
}

struct Element {
    name: String,
    /// Around it.
    outer: Style,
    bottom: f64,
    /// How many blocks came before it, and the margin that was to go above the next.
    before: (usize, f64),
    /// Another block ended in it.
    has_block: bool,
}

struct Builder {
    blocks: Vec<Block>,
    tables: Vec<Table>,
    all_lists: Vec<List>,
    /// The tables that are open, from the outside in.
    open_tables: Vec<table::Open>,
    /// The last block takes more text.
    open: bool,
    style: Style,
    base: FontSpec,
    link_color: Color,
    /// Those that are open, from the outside in.
    lists: Vec<OpenList>,
    /// Of one that has no text yet.
    item: Option<Item>,
    /// Above the next block.
    top: f64,
    /// Above and below each, at least.
    gap: f64,
    /// A space here would follow another or start a line.
    blank: bool,
    /// An element started, and nothing came of it yet.
    due: bool,
    /// Qt wrote it, which keeps the spaces in its paragraphs.
    by_qt: bool,
    /// For the text that comes next.
    names: Vec<Rc<str>>,
}

impl Builder {
    fn new(font: &FontSpec, link_color: Color) -> Self {
        let style = Style {
            look: Look::plain(font),
            block: Look::plain(font),
            left: 0.0,
            right: 0.0,
            align: None,
            first: 0.0,
            line_height: None,
            pre: false,
            keep: false,
            heading: 0,
            quote: 0,
            code: None,
            indent: 0,
            empty: false,
        };
        Self {
            blocks: Vec::new(),
            all_lists: Vec::new(),
            tables: Vec::new(),
            open_tables: Vec::new(),
            open: false,
            style,
            base: font.clone(),
            link_color,
            lists: Vec::new(),
            item: None,
            top: 0.0,
            gap: 0.0,
            blank: true,
            due: false,
            by_qt: false,
            names: Vec::new(),
        }
    }

    /// Ends the block at hand, and leaves room above the next one.
    fn end(&mut self, top: f64) {
        self.open = false;
        self.blank = true;
        self.top = self.top.max(top);
    }

    fn margin_below(&mut self, bottom: f64) {
        let after = self.blocks.len().wrapping_sub(1);
        if let Some(b) = self.blocks.last_mut()
            && !self.tables.iter().any(|t| t.blocks.end == after)
        {
            b.bottom = b.bottom.max(bottom);
        }
    }

    fn block(&mut self) -> &mut Block {
        if !self.open {
            let look = &self.style.block;
            let plain = look.font == self.base && *look == Look::plain(&self.base);
            self.blocks.push(Block {
                top: std::mem::take(&mut self.top).max(self.gap),
                bottom: self.gap,
                left: self.style.left,
                right: self.style.right,
                depth: self.depth() + self.style.indent,
                item: self.item.take(),
                align: self.style.align,
                first: self.style.first,
                line_height: self.style.line_height,
                pre: self.style.pre,
                heading: self.style.heading,
                quote: self.style.quote,
                code: self.style.code.clone(),
                blank: (!plain).then(|| Rc::new(look.clone())),
                ..Block::default()
            });
            (self.open, self.due) = (true, false);
        }
        self.blocks.last_mut().expect("there is one now")
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() || self.open_tables.last().is_some_and(|t| !t.in_cell) {
            return;
        }
        let look = self.style.look.clone();
        let plain = look.font == self.base && look == Look::plain(&self.base);
        let names = if text == "\u{fffc}" { Vec::new() } else { std::mem::take(&mut self.names) };
        let b = self.block();
        let start = b.text.len();
        b.names.extend(names.into_iter().map(|n| (start, n)));
        b.text.push_str(text);
        if !plain {
            let range = start..b.text.len();
            b.push_span(Span { range, look: Rc::new(look) });
        }
    }

    fn line_break(&mut self) {
        self.push("\u{2028}");
        self.blank = true;
    }

    /// Text without entities. Spaces run together outside of preformatted text.
    fn text(&mut self, text: &str) {
        if self.style.keep {
            for (i, line) in text.split('\n').enumerate() {
                if i > 0 {
                    self.block();
                    self.end(0.0);
                }
                self.push(line);
            }
            return;
        }
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            let space = c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{2028}');
            if !space || !self.blank {
                out.push(if space { ' ' } else { c });
            }
            self.blank = space;
        }
        self.push(&out);
    }

    fn scaled(&self, step: usize) -> f32 {
        (self.base.pixel_size * SIZES[step]).round()
    }

    fn fixed(&mut self) {
        self.style.look.set_families(vec![FIXED.into()]);
    }

    fn monospace(&mut self) {
        self.style.look.set_families(monospace());
    }

    fn resize(&mut self, step: usize) {
        (self.style.look.font.pixel_size, self.style.look.size) = (self.scaled(step), SizeBy::Step(step));
    }

    fn heading(&mut self, level: usize) {
        self.resize(6 - level);
        self.style.look.set_weight(700);
        self.style.block = self.style.look.clone();
        self.style.heading = level as u8;
    }

    fn link(&mut self, to: &str, title: &str) {
        self.style.look.link = Some(to.into());
        self.style.look.link_title = Some(title).filter(|t| !t.is_empty()).map(Rc::from);
        self.style.look.color = Some(self.link_color);
    }

    fn rule(&mut self) {
        self.end(0.0);
        self.block().rule = true;
        self.end(0.0);
    }

    fn image(&mut self, mut image: Image) {
        self.push("\u{fffc}");
        self.blank = false;
        let b = self.block();
        image.at = b.text.len().saturating_sub('\u{fffc}'.len_utf8());
        b.images.push(image);
    }

    fn done(mut self) -> Document {
        if self.blocks.is_empty() {
            self.blocks.push(Block::default());
        }
        self.tables.retain(|t| !t.cells.is_empty());
        let tables = self.tables.into_iter().map(Rc::new).collect();
        Document {
            blocks: self.blocks.into_iter().collect(),
            tables,
            lists: self.all_lists,
            base: self.base.into(),
            ..Document::default()
        }
    }

    fn depth(&self) -> usize {
        self.lists.last().map_or(0, |l| l.depth)
    }

    fn start_list(&mut self, style: ListStyle, start: usize) {
        let depth = self.depth() + 1;
        self.lists.push(OpenList { index: self.all_lists.len(), items: 0, depth, bare: false });
        self.all_lists.push(List { style, start });
    }

    fn next_item(&mut self) -> Option<Item> {
        let l = self.lists.last_mut()?;
        l.items += 1;
        l.bare = false;
        Some(Item { list: l.index, task: None })
    }
}

impl Block {
    /// Adds text's look, which goes on after the last one.
    fn push_span(&mut self, span: Span) {
        match self.spans.last_mut() {
            Some(l) if l.range.end == span.range.start && l.look == span.look => l.range.end = span.range.end,
            _ => {
                // Mostly it's the only one, and a vector starts with room for four.
                self.spans.reserve_exact(usize::from(self.spans.is_empty()));
                self.spans.push(span);
            }
        }
    }
}

/// Whether it is a family of those that code is given.
fn is_code(families: &[Rc<str>]) -> bool {
    families == monospace() || families.first().is_some_and(|f| &**f == FIXED)
}

/// What HTML's code is given, which reads `monospace` when it is written.
pub fn monospace() -> Vec<Rc<str>> {
    if cfg!(target_os = "linux") { vec![FIXED.into()] } else { courier() }
}

/// What `<pre>` is given in styled text.
pub fn courier() -> Vec<Rc<str>> {
    vec!["Courier New".into(), "courier".into()]
}

impl Document {
    /// What stands before each block that starts an item.
    pub fn marks(&self) -> Vec<Option<Mark>> {
        let mut counts = vec![0; self.lists.len()];
        self.blocks.iter().map(|b| self.mark(b, &mut counts)).collect()
    }

    /// The same of one, after so many items of each list.
    fn mark(&self, b: &Block, counts: &mut [usize]) -> Option<Mark> {
        let item = b.item?;
        let list = self.lists.get(item.list)?;
        counts[item.list] += 1;
        let n = list.start + counts[item.list] - 1;
        Some(match (item.task, &list.style) {
            (Some(done), _) => Mark::Text(if done { "☒" } else { "☐" }.into()),
            (None, ListStyle::Mark(m)) => m.clone(),
            (None, ListStyle::Numbers(style, end)) => Mark::Text(format!("{}{end}", number(n, *style))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What reads otherwise on purpose: a margin that another covers, the space between two paragraphs, a heading that
    /// keeps its size when it starts bold, and code by indent the same as code in a fence.
    const NOT_COPIED: [&str; 4] =
        ["a<blockquote>q<p>r</p></blockquote>b", "<p>a</p>\\n\\n<p>b</p>", "# **a** b", "    code\\n    b"];

    fn unescape(s: &str) -> String {
        s.replace("\\n", "\n")
            .replace("\\t", "\t")
            .replace("\\l", "\u{2028}")
            .replace("\\s", "\u{a0}")
            .replace("\\\\", "\\")
    }

    fn hex(c: Option<Color>) -> String {
        c.map_or("-".into(), |c| {
            let n = |v: f32| (v * 255.0).round() as u8;
            format!("#{:02x}{:02x}{:02x}{:02x}", n(c.a), n(c.r), n(c.g), n(c.b))
        })
    }

    fn describe(doc: &Document, html: bool) -> Vec<String> {
        let mut out = Vec::new();
        for (b, mark) in doc.blocks.iter().zip(doc.marks()) {
            let align = match b.align {
                Some(HAlign::Right) => "right",
                Some(HAlign::Center) => "center",
                Some(HAlign::Justify) => "justify",
                _ => "left",
            };
            let mark = match &mark {
                None => "-",
                Some(Mark::Disc) => "disc",
                Some(Mark::Circle) => "circle",
                Some(Mark::Square) => "square",
                Some(Mark::Text(t)) => match &**t {
                    "☒" => "checked",
                    "☐" => "unchecked",
                    t => t,
                },
            };
            out.push(format!(
                "B\t{}\t{} {} {} {} 0 {} {align} {}\t{mark}",
                b.text,
                b.top,
                b.bottom,
                b.left,
                b.right,
                b.depth,
                u8::from(b.pre)
            ));
            for s in b.spans.iter().filter(|s| !b.images.iter().any(|i| s.range == (i.at..i.at + 3))) {
                let (range, s) = (s.range.clone(), &s.look);
                let f = &s.font;
                let fixed = !html && !b.pre && f.families.first().is_some_and(|f| &**f == FIXED);
                let rise = match s.rise {
                    Rise::None => "-",
                    Rise::Super => "super",
                    Rise::Sub => "sub",
                };
                let row = format!(
                    "F\t{}\t{} {} {} {} {} {} {}\t{}\t{}\t{}\t{rise}",
                    &b.text[range],
                    f.pixel_size,
                    f.weight,
                    u8::from(f.italic),
                    u8::from(f.underline),
                    u8::from(f.strikeout),
                    u8::from(f.overline),
                    u8::from(fixed),
                    hex(s.color),
                    hex(s.background),
                    s.link.as_deref().unwrap_or("-"),
                );
                // The family isn't in the record.
                if !row.ends_with("\t13 400 0 0 0 0 0\t-\t-\t-\t-") {
                    out.push(row);
                }
            }
        }
        out
    }

    #[test]
    fn documents_read_as_qt_reads_them() {
        let font = FontSpec { families: vec!["Google Sans Flex".into()], pixel_size: 13.0, ..FontSpec::default() };
        let blue = Color::rgba(0.0, 0.0, 1.0, 1.0);
        let (mut count, mut wrong) = (0, 0);
        for doc in include_str!("../tests/data/rich.txt").split("\nD\t").skip(1) {
            let mut rows = doc.lines();
            let (format, source) = rows.next().unwrap().split_once('\t').unwrap();
            if NOT_COPIED.contains(&source) {
                continue;
            }
            let html_ = format == "html";
            let source = unescape(source);
            let doc = if html_ { html(&source, &font, blue) } else { markdown(&source, &font, blue, 0.0) };
            let want: Vec<String> = rows
                .map(|r| {
                    let mut f: Vec<&str> = r.split('\t').collect();
                    if f[0] == "B" {
                        f.pop();
                    }
                    // Qt keeps fractions of a pixel here and draws without them.
                    let r = unescape(&f.join("\t"));
                    r.replace("\t19.5 ", "\t20 ")
                        .replace("\t15.6 ", "\t16 ")
                        .replace("\t10.4 ", "\t10 ")
                        .replace("\t9.1 ", "\t9 ")
                })
                .collect();
            let got = describe(&doc, html_);
            count += 1;
            if got != want {
                wrong += 1;
                println!("{format} {source:?}");
                want.iter().filter(|w| !got.contains(w)).for_each(|w| println!("    - {w:?}"));
                got.iter().filter(|g| !want.contains(g)).for_each(|g| println!("    + {g:?}"));
            }
        }
        assert_eq!(wrong, 0, "of {count}");
    }

    #[test]
    fn numbers_too_large_are_read() {
        let read = |source: &str| html(source, &FontSpec::default(), Color::BLACK);
        assert_eq!(read("<font size='+2147483647'>x</font>").blocks[0].text.as_str(), "x");
        let doc = read("<ol start='18446744073709551615'><li>x<li>y</ol>");
        assert!(matches!(&doc.marks()[1], Some(Mark::Text(t)) if &**t == "2."));
    }
    // Qt keeps the font of the document then, so `font.bold` does nothing to a text that was saved and loaded again.
    #[test]
    fn a_whole_document_follows_the_font_it_was_written_with() {
        let (font, bold) = (Rc::default(), FontSpec { weight: 700, ..FontSpec::default() }.into());
        let saved = to_html(&html("a<b>b</b>", &font, Color::BLACK), None);
        let mut doc = html(&saved, &font, Color::BLACK);
        let weights = |doc: &Document| {
            let at = |i| {
                doc.blocks[0]
                    .spans
                    .iter()
                    .find(|s| s.range.contains(&i))
                    .map_or(doc.base.weight, |s| s.look.font.weight)
            };
            [at(0), at(1)]
        };
        doc.rebase(&bold);
        assert_eq!(weights(&doc), [700, 700]);
        doc.rebase(&font);
        assert_eq!(weights(&doc), [400, 700]);
    }
}
