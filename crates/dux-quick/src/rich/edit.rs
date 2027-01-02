//! Changing a document. Positions are byte offsets in its text, where one character stands between two blocks.

use std::cell::OnceCell;
use std::cmp::Reverse;
use std::ops::Range;
use std::rc::Rc;

use dux_scene::FontSpec;

use super::{Block, Cell, Document, Look, SIZES, SizeBy, Span, Table};

/// Before a block that starts a table's cell, and before the one after a table. What a text shows of them is up to it.
pub const CELL: char = '\u{fdd0}';
pub const AFTER_TABLE: char = '\u{fdd1}';

/// Whether a character ends a block.
pub fn is_break(c: char) -> bool {
    matches!(c, '\n' | CELL | AFTER_TABLE)
}

/// A block and a byte in its text.
type Place = (usize, usize);

/// In a document with tables, what is before each block and where it starts. Found when it is asked for, and again once
/// blocks are put in or go.
#[derive(Clone, Debug, Default)]
pub struct Places(OnceCell<Rc<(Vec<char>, Vec<usize>)>>);

impl PartialEq for Places {
    fn eq(&self, _: &Self) -> bool {
        // They follow from the rest of the document.
        true
    }
}

/// What a range covers. Whoever selects into a table from outside has all of it, and across cells all of them.
enum Reach {
    Flow(Place, Place),
    /// The cells of a table that are between the first and the last in both directions.
    Cells(usize, Vec<usize>),
}

impl Block {
    /// How a byte's character looks. `None` for the document's own look.
    fn look(&self, at: usize) -> Option<&Look> {
        self.spans.iter().find(|s| s.range.contains(&at)).map(|s| &*s.look)
    }

    /// A part of it, with its format.
    fn cut(&self, r: Range<usize>) -> Self {
        let moved = |at: usize| at.clamp(r.start, r.end) - r.start;
        let spans = self.spans.iter().map(|s| Span { range: moved(s.range.start)..moved(s.range.end), ..s.clone() });
        let mut images = self.images.clone();
        images.retain(|i| r.contains(&i.at));
        images.iter_mut().for_each(|i| i.at -= r.start);
        Self {
            text: self.text[r.clone()].into(),
            spans: spans.filter(|s| !s.range.is_empty()).collect(),
            images,
            names: self.names.iter().filter(|n| r.contains(&n.0)).map(|n| (n.0 - r.start, n.1.clone())).collect(),
            ..self.empty()
        }
    }

    /// One of the same format without text.
    fn empty(&self) -> Self {
        let (text, spans, images, names) = Default::default();
        Self { text, spans, images, names, blank: self.blank.clone(), code: self.code.clone(), ..*self }
    }

    /// Its text in another block.
    fn dressed(self, format: &Self) -> Self {
        let rule = format.rule && self.text.is_empty();
        Self { text: self.text, spans: self.spans, images: self.images, names: self.names, rule, ..format.empty() }
    }

    fn join(&mut self, other: Self) {
        let by = self.text.len();
        self.text += &other.text;
        for s in other.spans {
            self.push_span(Span { range: s.range.start + by..s.range.end + by, ..s });
        }
        self.images.extend(other.images.into_iter().map(|i| super::Image { at: i.at + by, ..i }));
        self.names.extend(other.names.into_iter().map(|(at, n)| (at + by, n)));
        self.rule &= self.text.is_empty();
    }

    pub(super) fn has_looks(&self) -> bool {
        self.blank.is_some() || !self.spans.is_empty()
    }

    pub(super) fn rebase(&mut self, old: &FontSpec, new: &FontSpec) {
        self.looks().for_each(|look| Rc::make_mut(look).rebase(old, new));
    }

    fn looks(&mut self) -> impl Iterator<Item = &mut Rc<Look>> {
        self.spans.iter_mut().map(|s| &mut s.look).chain(&mut self.blank)
    }

    fn write(&mut self, text: &str, look: Option<&Rc<Look>>) {
        let start = self.text.len();
        self.text += text;
        if let Some(look) = look.filter(|_| !text.is_empty()) {
            self.push_span(Span { range: start..self.text.len(), look: look.clone() });
        }
        self.rule &= self.text.is_empty();
    }
}

impl Document {
    pub fn plain(text: &str, base: &FontSpec) -> Self {
        let blocks = text.split('\n').map(|l| Block { text: l.into(), ..Block::default() }).collect();
        Self { blocks, base: Rc::new(base.clone()), ..Self::default() }
    }

    /// What is before each block, but for the first. `None` if those are all line feeds.
    pub fn breaks(&self) -> Option<&[char]> {
        (!self.tables.is_empty()).then(|| &*self.places().0)
    }

    /// Where each block starts.
    fn starts(&self) -> &[usize] {
        &self.places().1
    }

    fn places(&self) -> &(Vec<char>, Vec<usize>) {
        self.places.0.get_or_init(|| {
            let mut breaks = vec!['\n'; self.blocks.len() + 1];
            for t in &self.tables {
                breaks[t.blocks.end] = AFTER_TABLE;
                t.cells.iter().for_each(|c| breaks[c.blocks.start] = CELL);
            }
            let mut at = 0;
            let next = |(i, b): (usize, &Rc<Block>)| {
                at += if i > 0 { breaks[i].len_utf8() } else { 0 } + b.text.len();
                at - b.text.len()
            };
            let starts = self.blocks.iter().enumerate().map(next).collect();
            Rc::new((breaks, starts))
        })
    }

    /// The text of all blocks.
    pub fn flat(&self) -> String {
        let mut out = String::with_capacity(self.blocks.bytes() + self.blocks.len());
        let breaks = self.breaks();
        for (i, b) in self.blocks.iter().enumerate() {
            if i > 0 {
                out.push(breaks.map_or('\n', |b| b[i]));
            }
            out += &b.text;
        }
        out
    }

    /// How long it is.
    pub(crate) fn len(&self) -> usize {
        let last = self.blocks.len() - 1;
        if self.tables.is_empty() {
            self.blocks.bytes() + last
        } else {
            self.starts()[last] + self.blocks[last].text.len()
        }
    }

    /// A part of it.
    pub fn part(&self, r: Range<usize>) -> String {
        let (breaks, (first, start)) = (self.breaks(), self.block_at(r.start));
        let mut out = String::new();
        for (i, b) in self.blocks.range(first..self.blocks.len()).enumerate() {
            if i > 0 {
                out.push(breaks.map_or('\n', |b| b[first + i]));
            }
            out += &b.text;
            if start + out.len() >= r.end {
                break;
            }
        }
        out[r.start - start..r.end - start].into()
    }

    /// The block that a byte of the text is in, and where that starts.
    fn block_at(&self, at: usize) -> (usize, usize) {
        if self.tables.is_empty() {
            return self.blocks.at_byte(at);
        }
        let starts = self.starts();
        let b = starts.partition_point(|s| *s <= at).max(1) - 1;
        (b, starts[b])
    }

    pub fn locate(&self, at: usize) -> Place {
        let (b, start) = self.block_at(at);
        (b, (at - start).min(self.blocks[b].text.len()))
    }

    /// The cells a block is in, from the outside in, each with its table.
    fn cells_around(&self, block: usize) -> Vec<(usize, usize)> {
        let within =
            |(t, table): (usize, &Rc<Table>)| Some((t, table.cells.iter().position(|c| c.blocks.contains(&block))?));
        self.tables.iter().enumerate().filter(|(_, t)| t.blocks.contains(&block)).filter_map(within).collect()
    }

    /// Where a selection's fixed end and the one that moves are, given where they were put: one that comes into a table
    /// from outside has all of it, and one across cells has them from their start, or up to their end.
    pub fn settle(&self, anchor: usize, cursor: usize) -> (usize, usize) {
        if anchor == cursor || self.tables.is_empty() {
            return (anchor, cursor);
        }
        let (a, c) = (self.cells_around(self.locate(anchor).0), self.cells_around(self.locate(cursor).0));
        let same = a.iter().zip(&c).take_while(|(a, c)| a == c).count();
        let starts = self.starts();
        let of = |t: usize, i: usize| &self.tables[t].cells[i].blocks;
        match (a.get(same), c.get(same)) {
            (Some((t, a)), Some((other, c))) if t == other => {
                let (from, last) = (of(*t, *a), of(*t, *a).end - 1);
                let held =
                    if anchor < cursor { starts[from.start] } else { starts[last] + self.blocks[last].text.len() };
                (held, starts[of(*t, *c).start])
            }
            (a, c) => {
                let out = |at: usize, inside: Option<&(usize, usize)>, first: bool| match inside {
                    None => at,
                    Some((t, _)) if first => {
                        let before = self.tables[*t].blocks.start - 1;
                        starts[before] + self.blocks[before].text.len()
                    }
                    Some((t, _)) => starts[self.tables[*t].blocks.end],
                };
                (out(anchor, a, anchor < cursor), out(cursor, c, cursor < anchor))
            }
        }
    }

    /// The start of the next cell of the table around a position, or of the last one before. With `row` of the next
    /// row's first, or the last one of the row before.
    pub fn next_cell(&self, at: usize, forward: bool, row: bool) -> Option<usize> {
        let (t, i) = *self.cells_around(self.locate(at).0).last()?;
        let cells = &self.tables[t].cells;
        let other = |c: &&Cell| !row || c.row != cells[i].row;
        let found = if forward { cells[i + 1..].iter().find(other) } else { cells[..i].iter().rev().find(other) };
        Some(self.starts()[found?.blocks.start])
    }

    fn reach(&self, r: &Range<usize>) -> Reach {
        let (mut from, mut to) = (self.locate(r.start), self.locate(r.end));
        let (a, b) = (self.cells_around(from.0), self.cells_around(to.0));
        let same = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
        match (a.get(same), b.get(same)) {
            (Some((t, first)), Some((other, last))) if t == other => {
                let cells = &self.tables[*t].cells;
                let (a, b) = (&cells[*first], &cells[*last]);
                let rows = a.row.min(b.row)..=(a.row + a.rows).max(b.row + b.rows) - 1;
                let columns = a.column.min(b.column)..=(a.column + a.columns).max(b.column + b.columns) - 1;
                let inside = |c: &Cell| rows.contains(&c.row) && columns.contains(&c.column);
                Reach::Cells(*t, (0..cells.len()).filter(|i| inside(&cells[*i])).collect())
            }
            (first, last) => {
                if let Some((t, _)) = first {
                    let before = self.tables[*t].blocks.start - 1;
                    from = (before, self.blocks[before].text.len());
                }
                if let Some((t, _)) = last {
                    to = (self.tables[*t].blocks.end, 0);
                }
                Reach::Flow(from, to)
            }
        }
    }

    /// Puts blocks in the place of others, with the tables among them.
    fn put(&mut self, r: Range<usize>, mut blocks: Vec<Block>, tables: Vec<Table>) {
        self.places = Places::default();
        // Lines that come one by one mostly look alike, and then share that. Only some are looked at, as a line can have
        // thousands.
        let near = self.blocks.range(r.start.saturating_sub(1)..r.start + 1);
        let near: Vec<_> = near.flat_map(|b| b.spans.iter().map(|s| &s.look).chain(&b.blank).take(8)).collect();
        for look in blocks.iter_mut().flat_map(Block::looks) {
            if let Some(same) = near.iter().find(|l| **l == look) {
                *look = Rc::clone(same);
            }
        }
        let n = blocks.len();
        // What is put in after a block leaves that as it was, and undoing keeps both.
        let same = usize::from(!r.is_empty() && blocks.first() == Some(&*self.blocks[r.start]));
        self.blocks.splice(r.start + same..r.end, blocks.into_iter().skip(same).map(Rc::new));
        // The first block of a table's only cell is no reason to drop the table: one that goes has a block before it.
        self.tables.retain(|t| t.blocks.start <= r.start || t.blocks.end > r.end);
        let shifted = |at: usize| if at > r.start { at - r.len() + n } else { at };
        for t in self.tables.iter_mut().filter(|t| n != r.len() && t.blocks.end > r.start) {
            Rc::make_mut(t).shift(shifted);
        }
        self.tables.extend(tables.into_iter().map(|mut t| {
            t.shift(|at| at + r.start);
            Rc::new(t)
        }));
        self.tables.sort_by_key(|t| (t.blocks.start, Reverse(t.blocks.end)));
    }

    /// Gives what went of the text: more than asked for when a table goes along, or the rest of its cells.
    pub fn remove(&mut self, r: Range<usize>) -> Range<usize> {
        if r.is_empty() {
            return r;
        }
        match self.reach(&r) {
            Reach::Flow(from, to) => {
                let gone = if self.tables.is_empty() {
                    r
                } else {
                    let starts = self.starts();
                    starts[from.0] + from.1..starts[to.0] + to.1
                };
                let (first, last) = (&self.blocks[from.0], &self.blocks[to.0]);
                let format = if from.1 == 0 { last } else { first };
                let mut b = first.cut(0..from.1);
                b.join(last.cut(to.1..last.text.len()));
                let b = b.dressed(format);
                self.put(from.0..to.0 + 1, vec![b], Vec::new());
                gone
            }
            Reach::Cells(t, cells) => {
                let starts = self.starts().to_vec();
                let mut gone = r;
                for c in cells.into_iter().rev() {
                    let blocks = self.tables[t].cells[c].blocks.clone();
                    let last = blocks.end - 1;
                    gone.start = gone.start.min(starts[blocks.start]);
                    gone.end = gone.end.max(starts[last] + self.blocks[last].text.len());
                    let b = self.blocks[blocks.start].cut(0..0);
                    self.put(blocks, vec![b], Vec::new());
                }
                gone
            }
        }
    }

    /// How text typed at a position looks: as what is before it, or after it at a block's start.
    pub fn look_at(&self, at: usize) -> Look {
        let (block, at) = self.locate(at);
        let b = &self.blocks[block];
        let look = match b.text[..at].char_indices().next_back() {
            Some((i, _)) => b.look(i),
            None if b.text.is_empty() => b.blank.as_deref(),
            None => b.look(0),
        };
        look.cloned().unwrap_or_else(|| Look::plain(&self.base))
    }

    /// Where the link ends that a position is in or before.
    pub fn link_end(&self, at: usize) -> usize {
        let (index, from) = self.locate(at);
        let ahead = self.blocks[index].spans.iter().filter(|s| s.range.end > from && s.look.link.is_some());
        let mut ahead = ahead.peekable();
        let Some(mut last) = ahead.next() else { return at };
        while let Some(s) = ahead.next_if(|s| s.range.start == last.range.end && s.look.link == last.look.link) {
            last = s;
        }
        at - from + last.range.end
    }

    /// Text of one look, where each line but the first starts a block like that at the position.
    pub fn write(&mut self, at: usize, text: &str, look: &Look) {
        let look = Some(look).filter(|l| **l != Look::plain(&self.base)).cloned().map(Rc::new);
        let (index, at) = self.locate(at);
        let old = &self.blocks[index];
        let mut out = vec![old.cut(0..at)];
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push(Block { rule: false, blank: look.clone(), ..old.empty() });
            }
            out[i].write(line, look.as_ref());
        }
        let rest = old.cut(at..old.text.len());
        if let Some(l) = out.last_mut() {
            l.join(rest);
        }
        self.put(index..index + 1, out, Vec::new());
    }

    /// Puts another document in. At the start of the text its first block keeps its format, elsewhere it takes on that of
    /// the block it comes to. A list and a rule start a block there.
    pub fn insert(&mut self, at: usize, mut new: Self) {
        let (index, offset) = self.locate(at);
        let old = self.blocks[index].clone();
        let mut blocks: Vec<Block> = new.blocks.into_blocks();
        for i in blocks.iter_mut().filter_map(|b| b.item.as_mut()) {
            i.list += self.lists.len();
        }
        self.lists.append(&mut new.lists);
        let mut tables: Vec<Table> = new.tables.into_iter().map(Rc::unwrap_or_clone).collect();
        let before = old.cut(0..offset);
        if blocks[0].rule || at > 0 && blocks[0].item.is_some() && old.item.is_none() {
            blocks.insert(0, Block::default());
            tables.iter_mut().for_each(|t| t.shift(|at| at + 1));
        }
        let rest = old.cut(offset..old.text.len());
        // In Qt the rule goes through it, and `text` doesn't have it.
        if blocks.last().is_some_and(|b| b.rule) && !rest.text.is_empty() {
            blocks.push(old.empty());
        }
        let last = blocks.len() - 1;
        let first = std::mem::take(&mut blocks[0]);
        let format = if at == 0 { first.empty() } else { old.empty() };
        let mut joined = before.dressed(&format);
        joined.join(first);
        blocks[0] = joined;
        if !rest.text.is_empty() {
            blocks[last].join(rest);
        }
        self.put(index..index + 1, blocks, tables);
    }

    /// Changes how the text of a range looks.
    pub fn restyle(&mut self, r: Range<usize>, change: impl Fn(&mut Look)) {
        let plain = Look::plain(&self.base);
        let changed = |look: Option<&Look>| {
            let mut look = look.unwrap_or(&plain).clone();
            change(&mut look);
            Some(look).filter(|l| *l != plain).map(Rc::new)
        };
        self.each_in(r, |b, r| {
            if b.text.is_empty() {
                b.blank = changed(b.blank.as_deref());
                return;
            }
            let mut out = b.cut(0..r.start);
            let mut chosen = b.cut(r.clone());
            let mut at = 0;
            let end = (chosen.text.len()..chosen.text.len(), None);
            let mut spans = Vec::new();
            for (range, look) in chosen.spans.iter().map(|s| (s.range.clone(), Some(&*s.look))).chain([end]) {
                spans.push((at..range.start, changed(None)));
                at = range.end;
                spans.push((range, changed(look)));
            }
            chosen.spans.clear();
            for (range, look) in spans.into_iter().filter(|(r, _)| !r.is_empty()) {
                if let Some(look) = look {
                    chosen.push_span(Span { range, look });
                }
            }
            out.join(chosen);
            out.join(b.cut(r.end..b.text.len()));
            b.spans = out.spans;
        });
    }

    /// Changes the blocks a range touches.
    pub fn reformat(&mut self, r: Range<usize>, change: impl Fn(&mut Block)) {
        self.each_in(r, |b, _| change(b));
    }

    fn each_in(&mut self, r: Range<usize>, change: impl Fn(&mut Block, Range<usize>)) {
        let (from, to) = (self.locate(r.start), self.locate(r.end));
        self.blocks.change(from.0..to.0 + 1, |i, b| {
            let start = if i == from.0 { from.1 } else { 0 };
            let end = if i == to.0 { to.1 } else { b.text.len() };
            change(b, start..end);
        });
    }

    /// Takes a list's item out of the list, or a block back by a level: whether there was one.
    pub fn outdent(&mut self, at: usize) -> bool {
        let (index, at) = self.locate(at);
        if at > 0 || self.blocks[index].item.is_none() && self.blocks[index].depth == 0 {
            return false;
        }
        self.blocks.change(index..index + 1, |_, b| {
            if b.item.take().is_none() {
                b.depth -= 1;
            }
        });
        true
    }

    /// The text of the cells a range has, when it goes across some.
    pub fn text_of_cells(&self, r: &Range<usize>) -> Option<String> {
        let Reach::Cells(t, cells) = self.reach(r) else { return None };
        let text = |c: usize| {
            let blocks = self.blocks.range(self.tables[t].cells[c].blocks.clone());
            blocks.map(|b| &*b.text).collect::<Vec<_>>().join("\n")
        };
        Some(cells.into_iter().map(text).collect())
    }

    /// The part of a document in a range, on its own.
    pub fn slice(&self, r: Range<usize>) -> Self {
        let (blocks, tables): (Vec<Block>, _) = match self.reach(&r) {
            Reach::Flow(from, to) => {
                let blocks = from.0..to.0 + 1;
                let mut out = Vec::with_capacity(blocks.len() + 1);
                for i in blocks.clone() {
                    let b = &self.blocks[i];
                    let end = if i == to.0 { to.1 } else { b.text.len() };
                    if i > from.0 {
                        out.push(b.cut(0..end));
                    } else if b.item.is_some() && r.start > 0 && (from.1 < b.text.len() || b.text.is_empty()) {
                        // So that what it is put into doesn't become an item itself.
                        out.push(Block::default());
                        out.push(b.cut(from.1..end));
                    } else if from.1 > 0 {
                        // One that doesn't start here has only text.
                        out.push(b.cut(from.1..end).dressed(&Block::default()));
                    } else {
                        out.push(b.cut(0..end));
                    }
                }
                let more = out.len() - blocks.len();
                let inside = |t: &&Table| t.blocks.start >= blocks.start && t.blocks.end <= blocks.end;
                let tables = self.tables.iter().map(|t| &**t).filter(inside).cloned();
                let moved = tables.map(|mut t| {
                    t.shift(|at| at - blocks.start + more);
                    t
                });
                (out, moved.collect())
            }
            Reach::Cells(index, cells) => self.cut_table(index, &cells),
        };
        let tables = tables.into_iter().map(Rc::new).collect();
        let (lists, base) = (self.lists.clone(), self.base.clone());
        Self { blocks: blocks.into_iter().collect(), tables, lists, base, ..Self::default() }
    }

    /// Some cells as a table of their own.
    fn cut_table(&self, index: usize, cells: &[usize]) -> (Vec<Block>, Vec<Table>) {
        let old = &self.tables[index];
        let chosen = || cells.iter().map(|i| &old.cells[*i]);
        let row = chosen().map(|c| c.row).min().unwrap_or(0);
        let column = chosen().map(|c| c.column).min().unwrap_or(0);
        let mut table = Table { cells: Vec::new(), ..(**old).clone() };
        table.rows = chosen().map(|c| c.row + c.rows).max().unwrap_or(row) - row;
        let end = chosen().map(|c| c.column + c.columns).max().unwrap_or(column);
        table.columns = old.columns[column..end].to_vec();
        let mut blocks = vec![Block::default()];
        let mut inner = Vec::new();
        for c in chosen() {
            let start = blocks.len();
            blocks.extend(self.blocks.range(c.blocks.clone()).map(|b| (**b).clone()));
            for t in &self.tables[index + 1..] {
                if t.blocks.start >= c.blocks.start && t.blocks.end <= c.blocks.end {
                    let mut t = (**t).clone();
                    t.shift(|at| at - c.blocks.start + start);
                    inner.push(t);
                }
            }
            table.cells.push(Cell {
                blocks: start..blocks.len(),
                row: c.row - row,
                column: c.column - column,
                ..c.clone()
            });
        }
        table.blocks = 1..blocks.len();
        blocks.push(Block::default());
        inner.insert(0, table);
        (blocks, inner)
    }

    /// Gives all text without a font of its own another one.
    pub fn rebase(&mut self, base: &Rc<FontSpec>) {
        let old = std::mem::replace(&mut self.base, base.clone());
        self.blocks.change_some(0..self.blocks.len(), Block::has_looks, |_, b| b.rebase(&old, base));
    }
}

impl Look {
    /// Gives it another font in a text with the font `base`.
    pub fn set_font(&mut self, to: &FontSpec, base: &FontSpec) {
        let (old, own) = (&self.font, &mut self.own);
        macro_rules! compare {
            ($($field:ident)*) => {
                $(if to.$field != old.$field {
                    own.$field = to.$field != base.$field;
                })*
            };
        }
        compare!(families weight italic underline strikeout);
        self.font.clone_from(to);
    }

    fn rebase(&mut self, old: &FontSpec, new: &FontSpec) {
        let (f, own) = (&mut self.font, self.own);
        macro_rules! follow {
            ($($field:ident $(if $follows:expr)?),*) => {
                $(if $($follows &&)? f.$field == old.$field {
                    f.$field.clone_from(&new.$field);
                })*
            };
        }
        follow!(families if !own.families, weight if !own.weight, italic if !own.italic, underline if !own.underline,
            strikeout if !own.strikeout, stretch, overline, letter_spacing, word_spacing, caps, kerning, features, axes,
            hinting, typographic_line);
        match self.size {
            SizeBy::Base => f.pixel_size = new.pixel_size,
            SizeBy::Step(n) => f.pixel_size = (new.pixel_size * SIZES[n]).round(),
            SizeBy::Pixels | SizeBy::Points => {}
        }
    }
}

impl Table {
    pub(super) fn shift(&mut self, to: impl Fn(usize) -> usize) {
        self.blocks = to(self.blocks.start)..to(self.blocks.end);
        for c in &mut self.cells {
            c.blocks = to(c.blocks.start)..to(c.blocks.end);
        }
    }
}
