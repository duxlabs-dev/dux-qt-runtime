//! What an edited text looks like and where its letters are: line breaks in one line, passwords, text being composed.
//! Positions of the edited text are turned into those of the text that is laid out, and back.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use icu_properties::{CodePointMapData, props::BidiClass};

use crate::edit;
use crate::pictures::{self, Ink, Picture};
use crate::rich::{self, Block, Document, Part, Shape};
use dux_scene::{
    Affinity, FontSpec, HAlign, LineHeight, Point, Rect, Size, TextEngine, TextLayout, TextRequest, TextSpan,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Echo {
    Plain,
    /// A line: its line breaks take no room.
    Line,
    /// Nothing shows.
    Nothing,
    /// A sign for each letter, but for the one at `reveal`.
    Signs {
        sign: char,
        reveal: Option<usize>,
    },
}

/// Turns positions of the edited text into those of the shown one.
#[derive(Clone, Debug)]
pub struct View {
    pub echo: Echo,
    /// Where text is being composed.
    pub cursor: usize,
    /// It, as it shows, and the caret in it.
    pub preedit: String,
    pub caret: usize,
}

impl View {
    fn width(&self, at: usize, c: char) -> usize {
        match self.echo {
            Echo::Plain => c.len_utf8(),
            Echo::Line => usize::from(c != '\n') * c.len_utf8(),
            Echo::Nothing => 0,
            Echo::Signs { reveal, .. } if reveal == Some(at) => c.len_utf8(),
            Echo::Signs { sign, .. } => c.len_utf16() * sign.len_utf8(),
        }
    }

    fn before(&self, text: &str, at: usize) -> usize {
        match self.echo {
            Echo::Plain => at,
            _ => text[..at].char_indices().map(|(i, c)| self.width(i, c)).sum(),
        }
    }

    pub fn to(&self, text: &str, at: usize) -> usize {
        self.before(text, at) + if at > self.cursor { self.preedit.len() } else { 0 }
    }

    /// The caret, inside of what is being composed.
    pub fn caret(&self, text: &str) -> usize {
        self.before(text, self.cursor) + self.caret
    }

    pub fn from(&self, text: &str, at: usize) -> usize {
        let composed = self.before(text, self.cursor);
        let at = if at > composed { composed.max(at.saturating_sub(self.preedit.len())) } else { at };
        if self.echo == Echo::Plain {
            return at.min(text.len());
        }
        let mut width = 0;
        for (i, c) in text.char_indices() {
            if width >= at {
                return i;
            }
            width += self.width(i, c);
        }
        text.len()
    }

    /// `TextInput.displayText`.
    pub fn shown<'a>(&self, text: &'a str) -> Cow<'a, str> {
        let mut out = match self.echo {
            Echo::Plain | Echo::Line => Cow::Borrowed(text),
            Echo::Nothing => return Cow::Borrowed(""),
            Echo::Signs { sign, reveal } => {
                let one = |(i, c): (usize, char)| {
                    let (c, n) = if reveal == Some(i) { (c, 1) } else { (sign, c.len_utf16()) };
                    std::iter::repeat_n(c, n)
                };
                text.char_indices().flat_map(one).collect::<String>().into()
            }
        };
        if !self.preedit.is_empty() {
            let at = if matches!(self.echo, Echo::Line) { self.cursor } else { self.before(text, self.cursor) };
            out.to_mut().insert_str(at, &self.preedit);
        }
        out
    }

    /// What is laid out.
    pub fn laid_out<'a>(&self, text: &'a str) -> Cow<'a, str> {
        match self.shown(text) {
            t if self.echo == Echo::Line && t.contains('\n') => t.replace('\n', "").into(),
            t => t,
        }
    }
}

pub fn document_rtl(text: &str) -> bool {
    let classes = CodePointMapData::<BidiClass>::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match classes.get(c) {
            BidiClass::LeftToRight if depth == 0 => return false,
            BidiClass::RightToLeft | BidiClass::ArabicLetter if depth == 0 => return true,
            BidiClass::FirstStrongIsolate | BidiClass::LeftToRightIsolate | BidiClass::RightToLeftIsolate => depth += 1,
            BidiClass::PopDirectionalIsolate => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

/// Bytes from which on a text's paragraphs are mostly out of sight.
const LONG: usize = 32 << 10;

/// A paragraph and where it is.
#[derive(Clone, Debug)]
pub struct Row {
    /// Bytes of the shown text.
    pub start: usize,
    pub len: usize,
    pub at: Point,
    pub layout: Rc<dyn TextLayout>,
    /// Of the layout, which is elsewhere in memory for each of the rows of a long text.
    size: Size,
    natural: f64,
    lines: usize,
    right_to_left: bool,
    /// The table's cell it is in.
    cell: Option<Rect>,
    /// How wide the widest of a plain text's rows is up to this one, as laid out and without wrapping. A change goes on
    /// from there.
    widest: [f64; 2],
}

impl Row {
    fn new(start: usize, len: usize, at: Point, layout: Rc<dyn TextLayout>, cell: Option<Rect>) -> Self {
        let (size, natural, lines) = (layout.size(), layout.natural_width(), layout.lines());
        let (lines, right_to_left) = (lines.len(), lines.first().is_some_and(|l| l.right_to_left));
        Self { start, len, at, layout, size, natural, lines, right_to_left, cell, widest: [0.0; 2] }
    }
}

#[derive(Clone, Default)]
pub struct Page {
    pub rows: Vec<Row>,
    /// What formatted text has besides: the marks of lists, rules and borders, and pictures.
    pub marks: Vec<Part>,
    pub shapes: Vec<Shape>,
    pub pictures: Vec<Picture>,
    /// Tables, with the ends of the text before and after them.
    tables: Vec<([usize; 2], Rect)>,
    pub size: Size,
    /// Of the widest line without wrapping.
    pub natural: f64,
    /// Of the first line, from the top.
    pub baseline: f64,
    pub right_to_left: bool,
    /// How many lines the rows have.
    lines: usize,
    /// Of a text without formats, for the page after it.
    source: Option<Source>,
    /// The same of one with formats.
    done: Option<Box<(rich::Done, Rc<How>)>>,
}

/// What a page with formats was laid out by, but for its document.
struct How {
    base: TextRequest,
    /// Of the document.
    font: Rc<FontSpec>,
    room: f64,
    epoch: u64,
}

impl How {
    fn setting<'a>(&'a self, far: Option<&'a rich::Far<'a>>) -> rich::Setting<'a> {
        rich::Setting {
            line_height: LineHeight::Proportional(1.0),
            font: &self.base.font,
            width: Some(self.room).filter(|r| r.is_finite()),
            wrap: self.base.wrap,
            align: self.base.align,
            tab_stop: self.base.tab_stop,
            far,
        }
    }
}

/// What a page was made from.
#[derive(Clone)]
struct Source {
    len: usize,
    /// Of a single line, which the next one is compared with.
    text: Option<Rc<str>>,
    composed: Range<usize>,
    base: Rc<TextRequest>,
    epoch: u64,
    /// What lines that don't wrap are aligned in.
    room: f64,
}

/// How far a box moves in the room it has to itself. Below nothing when it has less than it needs.
pub fn shift(align: HAlign, free: f64) -> f64 {
    match align {
        HAlign::Right => free,
        HAlign::Center => free / 2.0,
        _ => 0.0,
    }
}

impl Page {
    /// Lays out each paragraph on its own. Those that `before` has too are taken from it, so that typing costs what
    /// the paragraph typed in does. `base` says how, with a width when lines wrap. `room` is what lines that don't wrap
    /// are aligned in. `kept` are the bytes at the start and at the end that the text of `before` has too, at least.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        t: &dyn TextEngine,
        text: &str,
        kept: [usize; 2],
        composed: Range<usize>,
        base: TextRequest,
        room: f64,
        before: Option<Self>,
        formats: Option<&crate::text_document::lines::Lines>,
    ) -> Self {
        let epoch = t.epoch();
        let mut before = before.filter(|p| p.source.as_ref().is_some_and(|s| s.epoch == epoch && *s.base == base));
        if let Some(p) =
            before.take_if(|p| kept[0] == text.len() && composed.is_empty() && p.is_whole(text.len(), room))
        {
            return p;
        }
        let mut lines = before.as_ref().map_or(0, |p| p.lines);
        let (mut rows, old) = before.and_then(|p| Some((p.rows, p.source?))).unzip();
        // The rows that aren't the same any more, and how long the text was.
        let (first, last, old_len) =
            rows.as_ref().zip(old.as_ref()).map_or((0, 0, 0), |(rows, old): (&Vec<Row>, &Source)| {
                let [head, tail] = kept;
                let plain = |r: &Row, composed: &Range<usize>, at: usize| {
                    composed.is_empty() || at + r.len <= composed.start || at >= composed.end
                };
                // Mostly nothing is, and then no row has to be looked at.
                let composing = !old.composed.is_empty() || !composed.is_empty();
                let same = head == old.len && head == text.len();
                // A paragraph ends with its line break, which has to be the same too.
                let first = if same { rows.len() } else { rows.partition_point(|r| r.start + r.len < head) };
                let first = rows[..if composing { first } else { 0 }]
                    .iter()
                    .position(|r| !plain(r, &old.composed, r.start) || !plain(r, &composed, r.start))
                    .unwrap_or(first);
                let from = if first == 0 { 0 } else { (rows[first - 1].start + rows[first - 1].len + 1).min(head) };
                let tail = tail.min(old.len - from).min(text.len() - from);
                // And starts after one.
                let last = first + rows[first..].partition_point(|r| r.start <= old.len - tail);
                let moved = |r: &Row| text.len() - (old.len - r.start);
                let last = last
                    + rows[if composing { last } else { rows.len() }..]
                        .iter()
                        .rposition(|r| !plain(r, &old.composed, r.start) || !plain(r, &composed, moved(r)))
                        .map_or(0, |i| i + 1);
                (first, last, old.len)
            });
        let mut rows = rows.take().unwrap_or_default();
        let start = rows[..first].last().map_or(0, |r| r.start + r.len + 1);
        if text.len() != old_len {
            for r in &mut rows[last..] {
                r.start = text.len() - (old_len - r.start);
            }
        }
        // Where the rest starts, past the line break before it.
        let end = rows.get(last).map_or(text.len(), |r| r.start - 1);
        let mut new = Vec::new();
        let (base, old_room) = match old {
            Some(old) => (old.base, Some(old.room)),
            None => (Rc::new(base), None),
        };
        if start <= end {
            let long = text.len() > LONG;
            let mut start = start;
            for line in text[start..end].split('\n') {
                let end = start + line.len();
                let layout = if !composed.is_empty() && composed.start < end && composed.end > start {
                    let mut r = TextRequest { text: line.into(), ..(*base).clone() };
                    let range = composed.start.max(start) - start..composed.end.min(end) - start;
                    let mut font = r.font.clone();
                    font.underline = true;
                    let (color, background, link, rise, object) = (None, None, None, 0.0, None);
                    r.spans.push(TextSpan { range, font, color, background, link, rise, object });
                    t.layout(&r)
                } else if let Some(f) = formats
                    && !f.runs(first + new.len()).is_empty()
                {
                    let mut r = TextRequest { text: line.into(), ..(*base).clone() };
                    f.apply(first + new.len(), &mut r);
                    t.layout(&r)
                } else if long {
                    t.paragraph(line.into(), &base)
                } else {
                    t.layout(&TextRequest { text: line.into(), ..(*base).clone() })
                };
                new.push(Row::new(start, line.len(), Point::default(), layout, None));
                start = end + 1;
            }
        }
        let known = first + new.len();
        let count = |rows: &[Row]| rows.iter().map(|r| r.lines).sum::<usize>();
        lines = lines - count(&rows[first..last]) + count(&new);
        rows.splice(first..last, new);
        let mut p = Self { lines, ..Self::default() };
        if let Some(first) = rows.first().and_then(|r| r.layout.lines().first()) {
            (p.baseline, p.right_to_left) = (first.baseline, first.right_to_left);
        }
        // Down from the first new row, until one after them is where it was.
        let below = |r: &Row| r.at.y + r.size.h;
        let (mut y, mut widest) = rows[..first].last().map_or_else(Default::default, |r| (below(r), r.widest));
        for (i, r) in rows.iter_mut().enumerate().skip(first) {
            widest = [widest[0].max(r.size.w), widest[1].max(r.natural)];
            if i >= known && (r.at.y, r.widest) == (y, widest) {
                break;
            }
            (r.at.y, r.widest) = (y, widest);
            y += r.size.h;
        }
        if let Some(last) = rows.last() {
            [p.size.w, p.natural] = last.widest;
            p.size.h = below(last);
        }
        let room = p.room(room);
        if base.width.is_none() {
            let moved = if old_room == Some(room) { first..known } else { 0..rows.len() };
            for r in &mut rows[moved] {
                let align = if base.align == HAlign::Start && r.right_to_left { HAlign::Right } else { base.align };
                r.at.x = shift(align, room - r.size.w).max(0.0);
            }
        }
        Self { rows, source: Some(Source { len: text.len(), text: None, composed, base, epoch, room }), ..p }
    }

    fn room(&self, room: f64) -> f64 {
        if room.is_finite() { room } else { self.size.w }
    }

    fn is_whole(&self, len: usize, room: f64) -> bool {
        self.source.as_ref().is_some_and(|s| s.len == len && s.composed.is_empty() && s.room == self.room(room))
    }

    /// Keeps the text it shows, see [`Self::kept_in`].
    pub fn with_text(mut self, text: Rc<str>) -> Self {
        self.source.iter_mut().for_each(|s| s.text = Some(text.clone()));
        self
    }

    /// What the page and `text` have in common at the start and at the end, if it kept its own.
    pub fn kept_in(&self, text: &str) -> [usize; 2] {
        let old = self.source.as_ref().and_then(|s| s.text.as_ref());
        old.map_or([0; 2], |old| edit::common(old.as_bytes(), text.as_bytes()))
    }

    /// The same when the text differs by `kept` without what is being composed, now at `composed`.
    pub fn kept_beside(&self, kept: [usize; 2], len: usize, composed: &Range<usize>) -> [usize; 2] {
        let Some(old) = &self.source else { return [0; 2] };
        let mut out = kept;
        for (composed, len) in [(&old.composed, old.len), (composed, len)] {
            if !composed.is_empty() {
                out = [out[0].min(composed.start), out[1].min(len - composed.end)];
            }
        }
        out
    }

    /// The page of a document. What it has in common with that of the page before is taken from there. `base` and `room`
    /// are as for a plain text, and `ink` is what the pictures show.
    pub fn of_document(
        doc: &Rc<Document>,
        t: &dyn TextEngine,
        base: &TextRequest,
        room: f64,
        before: Option<Self>,
        ink: &[Option<Ink>],
    ) -> Self {
        let epoch = t.epoch();
        let is_same = |h: &How| h.epoch == epoch && h.room == room && h.base == *base && h.font == doc.base;
        let mut p = before.filter(|p| p.done.as_ref().is_some_and(|d| is_same(&d.1))).unwrap_or_default();
        if let Some(d) = p.done.as_ref().filter(|d| d.0.is_of(doc)) {
            p.pictures = pictures::placed(&d.0.pictures, ink);
            return p;
        }
        let (done, how) = p.done.take().map(|d| *d).unzip();
        let how = how.unwrap_or_else(|| Rc::new(How { base: base.clone(), font: doc.base.clone(), room, epoch }));
        let far = |b: &Rc<Block>, width| {
            let (how, b) = (how.clone(), b.clone());
            t.formatted(Rc::new(move |metrics| how.setting(None).request(&b, &how.font, width, metrics)))
        };
        // What is aligned in the widest line is laid out whenever that changes, and needs its letters then.
        let goes_by_widest = room.is_infinite() && (base.align != HAlign::Start || doc.blocks.is_aligned());
        let is_long = !goes_by_widest && doc.blocks.bytes() > LONG;
        let setting = how.setting(is_long.then_some(&far));
        let row = |i: usize| p.rows.get(i).filter(|r| r.cell.is_none()).map(|r| r.layout.clone());
        let (new, done, from, joint) = rich::place_again(doc, t, &setting, done, row);
        // What is below only moves.
        let last = joint.as_ref().map_or([p.rows.len(), p.marks.len(), p.shapes.len(), p.tables.len()], |[was, _]| {
            [was.block, was.marks, was.shapes, was.tables]
        });
        let breaks = doc.breaks();
        let mut blocks = doc.blocks.range(from.block..doc.blocks.len()).enumerate();
        let mut start = p.rows[..from.block].last().map_or(0, |r| r.start + r.len);
        let (mut rows, mut marks) = (Vec::with_capacity(new.parts.len()), Vec::new());
        for part in new.parts {
            // The blocks' numbers are old ones in a table that only moved, but all come in order.
            let Some((i, b)) = part.block.and_then(|_| blocks.next()) else {
                marks.push(part);
                continue;
            };
            let i = from.block + i;
            if i > 0 {
                start += breaks.map_or(1, |b| b[i].len_utf8());
            }
            let row = Row::new(start, b.text.len(), part.at, part.layout, part.cell.map(|c| *c));
            p.lines += row.lines;
            rows.push(row);
            start += b.text.len();
        }
        p.lines -= p.rows[from.block..last[0]].iter().map(|r| r.lines).sum::<usize>();
        rich::replace(&mut p.rows, from.block..last[0], rows);
        rich::replace(&mut p.marks, from.marks..last[1], marks);
        rich::replace(&mut p.shapes, from.shapes..last[2], new.shapes);
        if let Some([was, here]) = joint {
            let old = p.rows[here.block].start;
            let new = start + breaks.map_or(1, |b| b[here.block].len_utf8());
            let by = here.y() - was.y();
            for r in &mut p.rows[here.block..] {
                r.start = r.start - old + new;
                r.at.y += by;
                r.cell.iter_mut().for_each(|c| c.y += by);
            }
            p.marks[here.marks..].iter_mut().for_each(|m| m.at.y += by);
            p.shapes[here.shapes..].iter_mut().for_each(|s| s.rect.y += by);
            for (ends, rect) in &mut p.tables[last[3]..] {
                *ends = ends.map(|at| at + new - old);
                rect.y += by;
            }
        }
        let before_and_after =
            |b: Range<usize>| [p.rows[b.start - 1].start + p.rows[b.start - 1].len, p.rows[b.end].start];
        let tables: Vec<_> = new.tables.into_iter().map(|(b, r)| (before_and_after(b), r)).collect();
        rich::replace(&mut p.tables, from.tables..last[3], tables);
        p.pictures = pictures::placed(&done.pictures, ink);
        (p.size, p.natural) = (new.size, new.natural_width);
        if from.block == 0 {
            (p.baseline, p.right_to_left) = (new.baseline, new.right_to_left);
        }
        p.done = Some(Box::new((done, how)));
        p
    }

    pub fn link_at(&self, p: Point) -> Option<Rc<str>> {
        let here = self.rows.iter().filter(|r| (r.at.y..r.at.y + r.size.h).contains(&p.y));
        here.filter_map(|r| r.layout.link_at(Point::new(p.x - r.at.x, p.y - r.at.y))).next()
    }

    fn row(&self, at: usize) -> &Row {
        &self.rows[self.rows.partition_point(|r| r.start <= at).max(1) - 1]
    }

    pub fn is_leftward(&self, at: usize) -> bool {
        if self.source.is_some() { self.right_to_left } else { self.row(at).right_to_left }
    }

    /// The caret's place, without a width.
    pub fn caret(&self, at: usize) -> Rect {
        let (row, mut r) = (self.row(at), self.caret_in_row(at));
        // An empty paragraph after a table has no room of its own, and the caret stands beside the table.
        if row.len == 0 && self.tables.binary_search_by_key(&row.start, |t| t.0[1]).is_ok() {
            r.y -= row.size.h
        }
        r
    }

    fn caret_in_row(&self, at: usize) -> Rect {
        let row = self.row(at);
        let r = row.layout.caret((at - row.start).min(row.len), Affinity::After);
        Rect::new(r.x + row.at.x, r.y + row.at.y, 0.0, r.h)
    }

    /// The position nearest to a point in the line there. Above and below the text are its start and its end.
    pub fn hit(&self, p: Point) -> usize {
        if p.y < 0.0 {
            return 0;
        }
        if p.y >= self.size.h {
            return self.rows.last().map_or(0, |r| r.start + r.len);
        }
        for ([before, after], r) in &self.tables {
            if (r.y..r.bottom()).contains(&p.y) && !(r.x..r.right()).contains(&p.x) {
                return if p.x < r.x { *before } else { *after };
            }
        }
        let Some(row) = self.row_near(p) else { return 0 };
        if row.cell.is_some() && p.y >= row.at.y + row.size.h {
            return row.start + row.len;
        }
        // Where two paragraphs meet is still the upper one, after its end.
        if row.cell.is_none()
            && p.y == row.at.y
            && let Some(above) = self.rows[..self.rows.partition_point(|r| r.start < row.start)].last()
            && above.cell.is_none()
            && above.at.y + above.size.h == p.y
        {
            return above.start + above.len;
        }
        row.start + row.layout.hit(Point::new(p.x - row.at.x, p.y - row.at.y)).0
    }

    /// The row a point is in. What is between two of them belongs to the lower one, and a cell has its own.
    fn row_near(&self, p: Point) -> Option<&Row> {
        if self.tables.is_empty()
            && let Some(row) = self.rows.get(self.rows.partition_point(|r| r.at.y + r.size.h <= p.y))
        {
            return Some(row);
        }
        let past = |from: f64, to: f64, at: f64| (from - at).max(at - to).max(0.0);
        // What is between two cells is part of the first.
        let near = |from: f64, to: f64, at: f64| (from - at).max((at - to) * 1e-3).max(0.0);
        let key = |r: &Row| {
            let (from, to) = (r.at.y, r.at.y + r.size.h);
            let own = (p.y >= to, past(from, to, p.y));
            match r.cell {
                Some(c) => ((false, near(c.y, c.bottom(), p.y)), near(c.x, c.right(), p.x), own),
                None => (own, 0.0, own),
            }
        };
        let order = |a: &f64, b: &f64| a.total_cmp(b);
        self.rows.iter().min_by(|a, b| {
            let (a, b) = (key(a), key(b));
            let first = a.0.0.cmp(&b.0.0).then(order(&a.0.1, &b.0.1)).then(order(&a.1, &b.1));
            first.then(a.2.0.cmp(&b.2.0)).then(order(&a.2.1, &b.2.1))
        })
    }

    /// Whether the letters of a range are drawn at `x`.
    pub fn covers(&self, range: Range<usize>, p: Point) -> bool {
        let row = self.row(range.start);
        let range = range.start - row.start..(range.end - row.start).min(row.len);
        let p = Point::new(p.x - row.at.x, p.y - row.at.y);
        row.layout.range_rects(range).iter().any(|r| r.contains(p))
    }

    /// The caret's place a line up or down, at `x`. `None` past the first and the last.
    pub fn next_line(&self, at: usize, x: f64, down: bool) -> Option<usize> {
        let r = self.caret_in_row(at);
        let lines = self.rows.iter().flat_map(|r| r.layout.lines().iter().map(|l| (r.at.y + l.rect.y, l.rect.h)));
        // The nearest line may be in a cell that isn't above or below this one.
        let mut to: Vec<f64> = if down {
            lines.map(|(y, _)| y + 0.5).filter(|y| *y > r.bottom() - 0.5).collect()
        } else {
            lines.map(|(y, h)| y + h - 0.5).filter(|y| *y < r.y + 0.5).collect()
        };
        to.sort_by(|a, b| if down { a.total_cmp(b) } else { b.total_cmp(a) });
        to.into_iter().map(|y| self.hit(Point::new(x, y))).find(|at| {
            let new = self.caret_in_row(*at);
            if down { new.y > r.bottom() - 0.5 } else { new.bottom() < r.y + 0.5 }
        })
    }

    /// The end of the caret's line.
    pub fn line_end(&self, at: usize, end: bool) -> usize {
        let r = self.caret(at);
        let (row, y) = (self.row(at), r.y + r.h / 2.0);
        let line = row.layout.lines().iter().find(|l| y - row.at.y < l.rect.bottom());
        let Some(line) = line.or(row.layout.lines().last()) else { return at };
        if !end {
            return row.start + line.range.start;
        }
        if line.range.end == row.len {
            return row.start + row.len;
        }
        // The position after a line that wraps is on the next one.
        let x = if line.right_to_left { -1e6 } else { 1e6 };
        row.start + row.layout.hit(Point::new(x, y - row.at.y)).0
    }

    pub fn lines(&self) -> usize {
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pictures::{Found, Roomy};
    use crate::rich::Difference;
    use dux_scene::{FontMetrics, FontSpec, Path, TextLine};
    use std::any::Any;
    use std::cell::Cell;

    fn view(echo: Echo, cursor: usize, preedit: &str) -> View {
        View { echo, cursor, preedit: preedit.into(), caret: preedit.len() }
    }

    /// Lines as tall as their number of letters.
    struct Engine(Cell<usize>);

    #[derive(Debug)]
    struct Laid(TextRequest, Vec<TextLine>);

    impl TextLayout for Laid {
        fn size(&self) -> Size {
            Size::new(self.0.text.len() as f64, 1.0 + self.0.text.len() as f64)
        }
        fn natural_width(&self) -> f64 {
            self.size().w
        }
        fn lines(&self) -> &[TextLine] {
            &self.1
        }
        fn truncated(&self) -> bool {
            false
        }
        fn caret(&self, _: usize, _: Affinity) -> Rect {
            Rect::default()
        }
        fn hit(&self, _: Point) -> (usize, Affinity) {
            (0, Affinity::After)
        }
        fn range_rects(&self, _: Range<usize>) -> Vec<Rect> {
            Vec::new()
        }
        fn link_at(&self, _: Point) -> Option<Rc<str>> {
            None
        }
        fn objects(&self) -> Vec<(usize, Rect)> {
            Vec::new()
        }
        fn ink(&self) -> Rect {
            Rect::default()
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    impl TextEngine for Engine {
        fn layout(&self, r: &TextRequest) -> Rc<dyn TextLayout> {
            self.0.set(self.0.get() + 1);
            let line = TextLine {
                range: 0..r.text.len(),
                rect: Rect::default(),
                baseline: r.text.len() as f64,
                height: 0.0,
                right_to_left: r.text.starts_with('b'),
            };
            Rc::new(Laid(r.clone(), vec![line]))
        }
        fn metrics(&self, _: &FontSpec) -> FontMetrics {
            FontMetrics::default()
        }
        fn advance(&self, _: &str, _: &FontSpec) -> f64 {
            0.0
        }
        fn tight_bounds(&self, _: &str, _: &FontSpec) -> Rect {
            Rect::default()
        }
        fn outline(&self, _: &str, _: &FontSpec) -> Path {
            Path::default()
        }
        fn add_font_file(&self, _: &std::path::Path) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
        fn families(&self) -> Vec<String> {
            Vec::new()
        }
        fn resolve_family(&self, _: &FontSpec) -> String {
            String::new()
        }
        fn epoch(&self) -> u64 {
            0
        }
    }

    #[test]
    fn a_page_after_another_is_as_a_new_one() {
        let t = Engine(Cell::default());
        let base = TextRequest::new("", FontSpec::default());
        let mut seed = 7u32;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let laid = |r: &Row| {
            let l = r.layout.as_any().downcast_ref::<Laid>().unwrap();
            (r.start, r.len, r.at, l.0.text.clone(), l.0.spans.iter().map(|s| s.range.clone()).collect::<Vec<_>>())
        };
        let rows = |p: &Page| p.rows.iter().map(laid).collect::<Vec<_>>();
        let rest = |p: &Page| (p.size, p.natural, p.baseline, p.right_to_left, p.lines);
        let mut text = String::new();
        let mut last = Page::default();
        for _ in 0..4000 {
            let at = random(text.len() + 1);
            let end = (at + random(4)).min(text.len());
            let new: String = (0..random(5)).map(|_| ["a", "b", "\n"][random(3)]).collect();
            text.replace_range(at..end, &new);
            let from = random(text.len() + 1);
            let composed = if random(3) == 0 { from..(from + random(3)).min(text.len()) } else { 0..0 };
            let mut kept = last.kept_in(&text);
            if random(2) == 0 && kept != [text.len(); 2] {
                // Fewer than there are.
                kept = kept.map(|n| n.saturating_sub(random(4)));
            }
            let room = [9.0, 9.0, 12.0, f64::INFINITY][random(4)];
            let page = |before| {
                Page::new(&t, &text, kept, composed.clone(), base.clone(), room, before, None)
                    .with_text(text.as_str().into())
            };
            // Somebody may hold the one before.
            let before = if random(2) == 0 { last.clone() } else { last };
            let (next, fresh) = (page(Some(before)), page(None));
            assert_eq!(rows(&next), rows(&fresh), "{text:?} {composed:?}");
            assert_eq!(rest(&next), rest(&fresh), "{text:?}");
            last = next;
        }
        // Only the paragraph typed in is laid out.
        let page = |text: &str, before: Option<Page>| {
            let kept = before.as_ref().map_or([0; 2], |b| b.kept_in(text));
            Page::new(&t, text, kept, 0..0, base.clone(), 9.0, before, None).with_text(text.into())
        };
        let first = page("a\nbb\nccc\ndddd", None);
        for (text, max_layouts) in [
            ("a\nbb\nccc\ndddd", 0),
            ("a\nbb\ncxcc\ndddd", 1),
            ("a\nbb\nc\ncc\ndddd", 2),
            ("a\nccc\ndddd", 1),
            ("a\nbb\nccc\ndddde", 1),
        ] {
            t.0.set(0);
            let next = page(text, Some(first.clone()));
            assert!(t.0.get() <= max_layouts, "{text:?} took {}", t.0.get());
            let fresh = page(text, None);
            assert_eq!((rows(&next), rest(&next)), (rows(&fresh), rest(&fresh)), "{text:?}");
        }
    }

    #[test]
    fn a_document_laid_out_again_is_as_a_new_one() {
        let t = Engine(Cell::default());
        let base = TextRequest::new("", FontSpec::default());
        let read = |html: &str| rich::html(html, &FontSpec::default(), dux_scene::Color::BLACK);
        let of = |doc: &Rc<Document>, room, before: Option<(Page, Roomy)>| {
            let (page, roomy) = before.unzip();
            let roomy = Roomy::new(doc.clone(), &t, roomy, |_, source, _| match source {
                "p" => Found::Failed("".into()),
                _ => Found::Loading,
            });
            (Page::of_document(&roomy.doc, &t, &base, room, page, &roomy.ink), roomy)
        };
        let laid = |l: &Rc<dyn TextLayout>| l.as_any().downcast_ref::<Laid>().unwrap().0.clone();
        let all = |p: &Page| {
            let rows: Vec<_> = p.rows.iter().map(|r| (r.start, r.len, r.at, r.cell, laid(&r.layout))).collect();
            let marks: Vec<_> = p.marks.iter().map(|m| (m.at, laid(&m.layout))).collect();
            let shapes: Vec<_> = p.shapes.iter().map(|s| (s.rect, s.border, s.color)).collect();
            let pictures: Vec<_> = p.pictures.iter().map(|p| p.rect).collect();
            let rest = (p.size, p.natural, p.baseline, p.right_to_left, p.lines);
            (rows, marks, shapes, pictures, p.tables.clone(), rest)
        };
        let parts = [
            "x",
            "<p>bb</p>",
            "<p>a</p><p></p>",
            "<ol><li>one<li>two</ol>",
            "a<img src=p width=3 height=5>b",
            "<p align=center>mid</p>",
            "<hr>",
            "<table border=1><tr><td>x<td><ol><li>y</ol></table>",
            "<table><tr><td>a<table><tr><td>in</table><td>b<tr><td><img src=q width=2></table>",
        ];
        let mut seed = 3u32;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let mut known = vec![Rc::new(read("<p>one</p><p>two</p>"))];
        let mut last = of(&known[0], 9.0, None);
        for i in 0..6000 {
            let mut doc = known[if random(6) == 0 { random(known.len()) } else { known.len() - 1 }].clone();
            let text = doc.flat();
            let at = text.floor_char_boundary(random(text.len() + 1));
            let end = text.floor_char_boundary((at + random(12)).min(text.len()));
            let old = doc.clone();
            let now = Rc::make_mut(&mut doc);
            match random(if text.len() > 400 { 4 } else { 12 }) {
                0..4 => _ = now.remove(at..end),
                4 => now.reformat(at..end, |b| b.align = Some(HAlign::Right)),
                5 => now.restyle(at..end, |l| l.font.weight = 700),
                6 => now.write(at, "q\nr", &rich::Look::plain(&FontSpec::default())),
                _ => now.insert(at, read(parts[random(parts.len())])),
            }
            let d = Difference::new(&old, &doc);
            assert_eq!([d.apply(&doc, false), d.apply(&old, true)], [&old, &doc].map(|d| (**d).clone()), "{i}");
            let text = doc.flat();
            assert_eq!(doc.len(), text.len(), "{i}");
            let at = text.floor_char_boundary(random(text.len() + 1));
            assert_eq!(doc.part(at..text.len()), text[at..], "{i}");
            let room = [9.0, 9.0, 9.0, 12.0, f64::INFINITY, f64::INFINITY][i / 50 % 6];
            last = of(&doc, room, Some(last));
            assert_eq!(all(&last.0), all(&of(&doc, room, None).0), "{i}: {text:?}");
            known.push(doc);
        }
        // The same item with a picture has another number in another list.
        let [doc, other] = [3, 7]
            .map(|n| Rc::new(read(&format!("<ol start={n}><li>a<img src=p width=3><li>b<img src=p width=3></ol>"))));
        let before = of(&doc, 9.0, None);
        assert_eq!(all(&of(&other, 9.0, Some(before)).0), all(&of(&other, 9.0, None).0));
        // Only the paragraph typed in is laid out, whether the others have tables among them or not.
        for part in ["<p>some</p>", "<p>some</p><table><tr><td>x</table>"] {
            let mut doc = Rc::new(read(&part.repeat(300)));
            let first = of(&doc, 9.0, None);
            let at = doc.len() / 2;
            Rc::make_mut(&mut doc).write(at, "x", &rich::Look::plain(&FontSpec::default()));
            t.0.set(0);
            of(&doc, 9.0, Some(first));
            assert!(t.0.get() < 9, "{part} took {}", t.0.get());
        }
    }

    #[test]
    fn there_and_back() {
        let text = "a\né😀b";
        let signs = Echo::Signs { sign: '●', reveal: None };
        let told = Echo::Signs { sign: '●', reveal: Some(8) };
        for (echo, cursor, preedit, shown) in [
            (Echo::Plain, 0, "", text),
            (Echo::Plain, 2, "xy", "a\nxyé😀b"),
            (Echo::Line, 2, "xy", "axyé😀b"),
            (signs, 4, "●", "●●●●●●●"),
            (told, 0, "", "●●●●●b"),
            (Echo::Nothing, 0, "", ""),
        ] {
            let v = view(echo, cursor, preedit);
            assert_eq!(v.laid_out(text), shown);
            let len = v.to(text, text.len()) + if cursor == text.len() { preedit.len() } else { 0 };
            assert_eq!(len, shown.len(), "{shown}");
            if echo == Echo::Nothing {
                continue;
            }
            for (at, c) in text.char_indices() {
                // A line break and what follows it are at the same place.
                if echo != Echo::Line || c != '\n' && at != 2 {
                    assert_eq!(v.from(text, v.to(text, at)), at, "{at} in {shown}");
                }
            }
        }
    }
}
