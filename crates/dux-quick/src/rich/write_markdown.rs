//! A document as Markdown, laid out as `QTextDocument` writes it. Where Qt loses something on the way, such as bold text
//! in a link or what follows a `<br>`, this keeps it.

use super::{Block, Code, Document, ListStyle, Look, Mark, is_code};

/// Longer lines break at a space.
const COLUMNS: usize = 80;

pub fn markdown(doc: &Document) -> String {
    let mut w = Writer { doc, marks: doc.marks(), out: String::new(), column: 0, widths: Vec::new(), fence: 0 };
    w.document();
    w.out
}

struct Writer<'a> {
    doc: &'a Document,
    marks: Vec<Option<Mark>>,
    out: String,
    /// Letters since the last line break.
    column: usize,
    /// How far the text of each list around is indented, from the outside in.
    widths: Vec<usize>,
    /// How many ticks are around the code that is being written.
    fence: usize,
}

/// The marks that are open in a line.
#[derive(Clone, Copy, Default, PartialEq)]
struct Open {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    /// How many ticks are around it, if it is code.
    code: usize,
}

impl Writer<'_> {
    fn document(&mut self) {
        let doc = self.doc;
        let table_at = |i| doc.table_at(i, 0);
        let mut i = 0;
        let mut before: Option<&Block> = None;
        while i < doc.blocks.len() {
            if let Some(t) = table_at(i) {
                self.out.push('\n');
                self.table(t);
                self.out.push('\n');
                i = doc.tables[t].blocks.end;
                before = None;
                if doc.blocks.get(i).is_some_and(|b| b.text.is_empty() && !b.rule) {
                    i += 1;
                }
                continue;
            }
            let b = &*doc.blocks[i];
            if !(b.text.is_empty() && !b.rule && table_at(i + 1).is_some()) {
                let next = doc.blocks.get(i + 1).filter(|_| table_at(i + 1).is_none());
                self.block(i, before, next.map(|b| &**b));
                before = Some(b);
            }
            i += 1;
        }
    }

    fn block(&mut self, index: usize, before: Option<&Block>, next: Option<&Block>) {
        let b = &*self.doc.blocks[index];
        let quotes = "> ".repeat(b.quote);
        if b.item.is_none() && before.is_some_and(|b| b.item.is_some()) {
            self.out += &quotes;
            self.out.push('\n');
        }
        self.widths.truncate(if b.item.is_some() { b.depth.saturating_sub(1) } else { b.depth });
        let indent = " ".repeat(self.widths.iter().sum());
        let inner = quotes + &indent;
        self.out += &inner;
        if let Some(Code::Fenced(language)) = &b.code {
            let starts = before.is_none_or(|p| p.code != b.code);
            if starts {
                // As many ticks as it takes not to end in the text.
                let lines = self.doc.blocks.range(index..self.doc.blocks.len()).take_while(|l| l.code == b.code);
                self.fence = lines.map(|l| longest_ticks(&l.text) + 1).fold(3, usize::max);
            }
            let ticks = "`".repeat(self.fence);
            if starts {
                self.out += &format!("{ticks}{language}\n{inner}");
            }
            self.out += &format!("{}\n", b.text);
            if next.is_none_or(|n| n.code != b.code) {
                self.out += &format!("{inner}{ticks}\n");
                self.out += if next.is_none() && index + 1 == self.doc.blocks.len() { "\n" } else { "" };
            }
            return;
        }
        if b.code == Some(Code::Indented) {
            self.out += &format!("    {}\n", b.text);
            self.out += if next.is_none_or(|n| n.code != b.code) { "\n" } else { "" };
            return;
        }
        if b.rule {
            self.out += "- - -\n";
            return;
        }
        if b.text.is_empty() && b.item.is_none() {
            // There are no empty paragraphs in Markdown.
            self.out += if index > 0 && !self.out.ends_with("\n\n") { "\n" } else { "" };
            return;
        }
        let mut hang = inner.clone();
        self.column = inner.len();
        if let Some(item) = b.item {
            let list = &self.doc.lists[item.list];
            let mark = match (&list.style, &self.marks[index]) {
                (ListStyle::Mark(Mark::Circle), _) => "* ".into(),
                (ListStyle::Mark(Mark::Square), _) => "+ ".into(),
                (ListStyle::Numbers(..), Some(Mark::Text(n))) => format!("{n}  "),
                _ => "- ".into(),
            };
            self.widths.resize(b.depth.saturating_sub(1), 2);
            self.widths.push(mark.len());
            hang += &" ".repeat(mark.len());
            self.out += &mark;
            self.column += mark.len();
            if let Some(done) = item.task {
                self.out += if done { "[x] " } else { "[ ] " };
                self.column += 4;
            }
        }
        if b.heading > 0 {
            self.out += &format!("{} ", "#".repeat(b.heading.into()));
        }
        let text = self.line(b, false);
        self.wrapped(&text, &hang, b.heading > 0);
        self.out.push('\n');
        if b.item.is_none() {
            // Quotes stay together by a line of their own.
            if let Some(n) = next.filter(|n| n.quote > 0 && b.quote > 0) {
                self.out += &"> ".repeat(n.quote.min(b.quote));
            }
            self.out.push('\n');
        }
    }

    /// Text with its marks, still in one line.
    fn line(&self, b: &Block, plain_bold: bool) -> String {
        let mut out = String::with_capacity(b.text.len());
        let mut open = Open::default();
        let mut link: Option<&Look> = None;
        let same = |a: &Look, b: &Look| (&a.link, &a.link_title) == (&b.link, &b.link_title);
        let is_code = |look: &Look| self.is_code(look);
        let code: String = b.spans.iter().filter(|s| is_code(&s.look)).map(|s| &b.text[s.range.clone()]).collect();
        let ticks = longest_ticks(&code) + 1;
        let mut at = 0;
        let end = (b.text.len()..b.text.len(), None);
        for (range, look) in b.spans.iter().map(|s| (s.range.clone(), Some(&*s.look))).chain([end]) {
            for (range, look) in [(at..range.start, None), (range.clone(), look)] {
                if range.is_empty() && range.end < b.text.len() {
                    continue;
                }
                let next = look.filter(|l| l.link.is_some());
                let wanted = self.marks_of(look.filter(|_| !range.is_empty()), b, plain_bold, ticks);
                if link.is_some() && !next.zip(link).is_some_and(|(a, b)| same(a, b) && !range.is_empty()) {
                    toggle(&mut out, &mut open, Open::default());
                    close_link(&mut out, link.take());
                }
                if range.is_empty() {
                    toggle(&mut out, &mut open, Open::default());
                    continue;
                }
                if link.is_none()
                    && let Some(l) = next
                {
                    toggle(&mut out, &mut open, Open::default());
                    out.push('\u{1}');
                    link = Some(l);
                }
                toggle(&mut out, &mut open, wanted);
                self.run(&mut out, b, range, open.code > 0);
            }
            at = range.end;
        }
        out
    }

    fn marks_of(&self, look: Option<&Look>, b: &Block, plain_bold: bool, ticks: usize) -> Open {
        let Some(l) = look else { return Open::default() };
        // In a font that is bold itself, what was made bold is still told from the rest.
        let (f, base, own) = (&l.font, &self.doc.base, l.own);
        Open {
            bold: f.weight > 400 && (own.weight || base.weight <= 400) && b.heading == 0 && !plain_bold,
            italic: f.italic && (own.italic || !base.italic),
            // A link is underlined by itself.
            underline: f.underline && (own.underline || !base.underline) && l.link.is_none(),
            strike: f.strikeout && (own.strikeout || !base.strikeout),
            code: if self.is_code(l) { ticks } else { 0 },
        }
    }

    fn is_code(&self, look: &Look) -> bool {
        is_code(&look.font.families) && (look.own.families || !is_code(&self.doc.base.families))
    }

    fn run(&self, out: &mut String, b: &Block, range: std::ops::Range<usize>, code: bool) {
        let text = &b.text[range.clone()];
        if code {
            *out += text;
            return;
        }
        for (i, c) in text.char_indices() {
            let at = range.start + i;
            let before = b.text[..at].chars().next_back();
            let after = b.text[at + c.len_utf8()..].chars().next();
            let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            match c {
                '\u{2028}' => *out += "<br>",
                '\u{fffc}' => {
                    if let Some(i) = b.images.iter().find(|i| i.at == at) {
                        let title = if i.title.is_empty() { String::new() } else { format!(" \"{}\"", i.title) };
                        *out += &format!("![{}]({}{title})", i.alt, i.source).replace(' ', "\u{2}");
                    }
                }
                '\\' | '`' => out.extend(['\\', c]),
                '*' if !(space(before) && space(after)) => *out += "\\*",
                '_' if !(space(before) && space(after) || word(before) && word(after)) => *out += "\\_",
                '~' if after == Some('~') || !space(before) && b.text[..at].contains('~') => *out += "\\~",
                '<' if after.is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '/' | '!')) => *out += "\\<",
                '&' if after.is_some_and(|c| c.is_ascii_alphabetic() || c == '#') => *out += "\\&",
                '[' if at == 0 || b.text[at..].contains("](") => *out += "\\[",
                c => out.push(c),
            }
        }
    }

    /// Breaks lines at spaces, each after `hang`.
    fn wrapped(&mut self, text: &str, hang: &str, whole: bool) {
        let text = text.trim_end_matches(' ');
        let text = if starts_block(text) { escape_start(text) } else { text.to_owned() };
        for (i, word) in text.split(' ').enumerate() {
            let len = word.chars().count();
            if i > 0 {
                if !whole && self.column + 1 + len > COLUMNS && !word.is_empty() && !starts_block(word) {
                    self.out.push('\n');
                    self.out += hang;
                    self.column = hang.len();
                } else {
                    self.out.push(' ');
                    self.column += 1;
                }
            }
            self.out += &word.replace('\u{2}', " ");
            self.column += len;
        }
    }

    fn table(&mut self, index: usize) {
        let t = &self.doc.tables[index];
        let mut rows = vec![vec![String::new(); t.columns.len()]; t.rows];
        for c in &t.cells {
            let bold = c.row == 0;
            let blocks = self.doc.blocks.range(c.blocks.clone());
            let text: Vec<_> = blocks.map(|b| self.line(b, bold).replace('\u{2}', " ").replace('|', "\\|")).collect();
            rows[c.row][c.column] = text.join("<br>");
        }
        let width = |s: &String| s.chars().count();
        let widths: Vec<usize> =
            (0..t.columns.len()).map(|c| rows.iter().map(|r| width(&r[c])).max().unwrap_or(0).max(1)).collect();
        for (n, row) in rows.iter().enumerate() {
            for (cell, w) in row.iter().zip(&widths) {
                self.out += &format!("|{cell}{}", " ".repeat(w - width(cell)));
            }
            self.out += "|\n";
            if n == 0 {
                widths.iter().for_each(|w| self.out += &format!("|{}", "-".repeat(*w)));
                self.out += "|\n";
            }
        }
    }
}

/// Closes and opens marks. The last one opened isn't always the first closed: Qt's order is the same both ways.
fn toggle(out: &mut String, open: &mut Open, to: Open) {
    if *open == to {
        return;
    }
    // Marks inside code are text.
    if open.code > 0 && to.code > 0 {
        toggle(out, open, Open { code: 0, ..*open });
    }
    fn marks(o: Open, ticks: &str) -> [(bool, &str); 5] {
        [(o.underline, "_"), (o.strike, "~~"), (o.bold, "**"), (o.italic, "*"), (o.code > 0, ticks)]
    }
    let ticks = "`".repeat(open.code.max(to.code));
    // A reader takes these spaces away. Without them a tick of the text could join them.
    let space = if ticks.len() > 1 { "\u{2}" } else { "" };
    let (closing, opening) = (format!("{space}{ticks}"), format!("{ticks}{space}"));
    let (old, new) = (marks(*open, &closing), marks(to, &opening));
    // Spaces are outside of what closes: a mark after one doesn't close anything.
    let end = out.trim_end_matches(' ').len();
    let spaces = out.split_off(end);
    for (was, is) in old.iter().zip(&new).rev() {
        if was.0 && !is.0 {
            *out += was.1;
        }
    }
    *out += &spaces;
    for (was, is) in old.iter().zip(&new) {
        if is.0 && !was.0 {
            *out += is.1;
        }
    }
    *open = to;
}

fn longest_ticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// The link's text is from its mark on.
fn close_link(out: &mut String, look: Option<&Look>) {
    let (Some(at), Some(look)) = (out.rfind('\u{1}'), look) else { return };
    let text = out.split_off(at)[1..].to_owned();
    let to = look.link.as_deref().unwrap_or_default();
    let title = look.link_title.as_ref().map_or(String::new(), |t| format!("\u{2}\"{t}\""));
    if text == to && title.is_empty() && to.contains("://") {
        *out += &format!("<{to}>");
    } else {
        *out += &format!("[{text}]({to}{title})");
    }
}

/// Whether a line that starts with this wouldn't be one of a paragraph.
fn starts_block(text: &str) -> bool {
    let word = text.split(' ').next().unwrap_or_default();
    let number = word.trim_start_matches(|c: char| c.is_ascii_digit());
    matches!(word, "-" | "+" | "*")
        || word.starts_with('>')
        || !word.is_empty() && word.chars().all(|c| c == '#')
        || number.len() < word.len() && matches!(number, "." | ")")
}

fn escape_start(text: &str) -> String {
    let at = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(0);
    format!("{}\\{}", &text[..at], &text[at..])
}

#[test]
fn ticks_in_code_are_read_back() {
    let font = dux_scene::FontSpec::default();
    let read = |source: &str| super::markdown(source, &font, dux_scene::Color::BLACK, 0.0);
    let content = |doc: &Document| -> Vec<_> {
        let is_code = |s: &super::Span| is_code(&s.look.font.families).then(|| s.range.clone());
        doc.blocks
            .iter()
            .map(|b| (b.text.clone(), b.code.clone(), b.spans.iter().filter_map(is_code).collect::<Vec<_>>()))
            .collect()
    };
    for source in [
        "````\na\n```\nb\n````\n\nafter",
        "~~~rust\n`````\n~~~",
        "``a`b``",
        "`` `a` `` and `c`",
        "``a`b``**``c```d``**",
        "`a`**`b`**",
        "- ``a`b``\n- [``a`b``](x)",
        "|``a`b``|c|\n|-|-|\n|d|e|",
    ] {
        let doc = read(source);
        let written = markdown(&doc);
        assert_eq!(content(&read(&written)), content(&doc), "{source:?} is written as {written:?}");
    }
}

// As Qt has it with the fonts of Linux. Elsewhere it goes by the weight of the font that was found.
#[test]
fn every_weight_above_the_usual_one_is_bold() {
    let font = dux_scene::FontSpec::default();
    for (weight, want) in [(300, "a b"), (400, "a b"), (450, "a **b**"), (500, "a **b**"), (700, "a **b**")] {
        let doc =
            super::html(&format!("a <span style='font-weight:{weight}'>b</span>"), &font, dux_scene::Color::BLACK);
        assert_eq!(markdown(&doc).trim(), want, "{weight}");
    }
}
