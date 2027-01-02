//! Where the paragraphs, tables and marks of a document go.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use dux_scene::{
    Cmd, Color, DisplayList, FontMetrics, FontSpec, HAlign, LineHeight, Paint, Point, Rect, RectCmd, Size, TextEngine,
    TextLayout, TextRequest, TextSpan, TextWrap,
};

use super::grid::{self, Frame};
use super::{Block, Document, INDENT, Image, Look, Mark, Rise, Stand};

/// A layout and where it goes, from the top left of the text.
#[derive(Clone)]
pub struct Part {
    pub at: Point,
    pub layout: Rc<dyn TextLayout>,
    /// Whose text it is, unless it is an item's mark.
    pub block: Option<u32>,
    /// The table's cell it is in.
    pub cell: Option<Box<Rect>>,
}

/// What isn't text: a rule, or what is around and behind a table's cells.
#[derive(Clone)]
pub struct Shape {
    pub rect: Rect,
    /// How wide its outline is, or 0 for one that is filled.
    pub border: f64,
    /// Instead of the text's.
    pub color: Option<Color>,
}

impl Shape {
    fn filled(rect: Rect, color: Option<Color>) -> Self {
        Self { rect, border: 0.0, color }
    }
}

#[derive(Clone, Default)]
pub struct Page {
    pub parts: Vec<Part>,
    pub shapes: Vec<Shape>,
    /// The pictures by their place in the document.
    pub pictures: Vec<(usize, Rect)>,
    pub size: Size,
    /// Without wrapping.
    pub natural_width: f64,
    /// Of the first line, from the top.
    pub baseline: f64,
    pub right_to_left: bool,
    /// The tables that are in no other, by their blocks.
    pub tables: Vec<(Range<usize>, Rect)>,
}

impl Part {
    /// Text that is no block of a document.
    pub fn new(at: Point, layout: Rc<dyn TextLayout>) -> Self {
        Self { at, layout, block: None, cell: None }
    }
}

pub struct Setting<'a> {
    pub font: &'a FontSpec,
    pub width: Option<f64>,
    pub wrap: TextWrap,
    pub align: HAlign,
    /// Where a paragraph has none of its own.
    pub line_height: LineHeight,
    pub tab_stop: f64,
    /// Lays out a paragraph of a document that is mostly out of sight.
    pub far: Option<&'a Far<'a>>,
}

pub type Far<'a> = dyn Fn(&Rc<Block>, Option<f64>) -> Rc<dyn TextLayout> + 'a;

impl Setting<'_> {
    /// What a block is laid out from, in a document with the font `base`. `metrics` measures a font.
    pub fn request(
        &self,
        b: &Block,
        base: &FontSpec,
        width: Option<f64>,
        metrics: &dyn Fn(&FontSpec) -> FontMetrics,
    ) -> TextRequest {
        let left = b.left + INDENT * b.depth as f64;
        let empty = b.blank.as_ref().filter(|_| b.text.is_empty());
        let mut r = TextRequest::new(b.text.as_str(), empty.map_or(self.font, |l| &l.font).clone());
        r.spans = spans(b, base, metrics);
        r.width = width.map(|w| (w - left - b.right).max(0.0));
        r.wrap = if b.pre { TextWrap::None } else { self.wrap };
        r.align = b.align.unwrap_or(self.align);
        r.line_height = b.line_height.unwrap_or(self.line_height);
        r.indent = b.first;
        r.document = true;
        r.leading = true;
        r.tab_stop = self.tab_stop;
        if b.images.iter().any(|i| i.stand != Stand::Top) {
            r.object_leading = -1.0;
        }
        r
    }
}

/// Makes room for the pictures of some blocks. `size` gives that of one by its place among them.
pub fn make_room(
    doc: &mut Document,
    t: &dyn TextEngine,
    blocks: Range<usize>,
    mut size: impl FnMut(usize, &Image) -> Size,
) {
    let (mut count, base) = (0, &doc.base);
    doc.blocks.change_some(
        blocks,
        |b| !b.images.is_empty(),
        |_, b| {
            for image in &mut b.images {
                let size = size(count, image);
                count += 1;
                let look = b.spans.iter().find(|s| s.range.contains(&image.at)).map(|s| &s.look);
                let m = t.metrics(look.map_or(base, |l| &l.font));
                let below = match image.stand {
                    Stand::Bottom => 0.0,
                    Stand::Middle => size.h / 2.0 - m.x_height.round() / 4.0,
                    Stand::Top => (size.h - m.ascent + m.descent) / 2.0,
                };
                // As Qt's numbers have it, in parts of 64.
                image.room = (size, -((below * 64.0).floor() / 64.0) as f32);
            }
        },
    );
}

pub fn place(doc: &Document, t: &dyn TextEngine, s: &Setting<'_>) -> Page {
    let mut p = Placer::new(doc, t, s);
    let all = 0..doc.blocks.len();
    p.count(all.clone(), 0, &mut vec![0; doc.lists.len()]);
    let width = if p.goes_by_widest() { Some(p.flow(all.clone(), 0, None).natural_width) } else { s.width };
    p.flow(all, 0, width)
}

pub(super) struct Placer<'a> {
    doc: &'a Document,
    t: &'a dyn TextEngine,
    s: &'a Setting<'a>,
    /// The blocks that have pictures or are items, of those that come next: each picture's place in the document, of a
    /// block's first one, and each item's mark.
    first_image: Vec<(usize, usize)>,
    marks: Vec<(usize, Mark)>,
    /// The mark that was drawn last, with its font and where it goes from its text's start on the baseline. Most items
    /// of a list have the same.
    last_mark: RefCell<Option<(Mark, FontSpec, Point, Rc<dyn TextLayout>)>>,
}

/// How far down the blocks of a flow go.
#[derive(Clone, Copy, Default)]
pub struct At {
    pub y: f64,
    /// The margin under the last block, which that of the next can cover.
    pub below: f64,
    pub after_table: bool,
}

/// What there is already of the next paragraph or table.
pub(super) enum Known {
    Nothing,
    Paragraph(Rc<dyn TextLayout>),
    Table(Rc<Page>),
}

/// The spans of a block for the engine: raised text is smaller, and pictures have theirs.
fn spans(b: &Block, base: &FontSpec, metrics: &dyn Fn(&FontSpec) -> FontMetrics) -> Vec<TextSpan> {
    let mut out = Vec::with_capacity(b.spans.len() + b.images.len());
    let mut push = |range: Range<usize>, look: Option<&Look>, image: Option<&Image>| {
        if range.is_empty() || look.is_none() && image.is_none() {
            return;
        }
        let mut font = look.map_or(base, |l| &l.font).clone();
        let mut rise = 0.0;
        if let Some(by) = look.map(|l| l.rise).filter(|r| *r != Rise::None) {
            let m = metrics(&font);
            rise = if by == Rise::Super { m.ascent / 2.0 } else { -m.descent / 2.0 } as f32;
            font.pixel_size = (font.pixel_size * 2.0 / 3.0).floor();
        }
        let (color, background) = look.map_or((None, None), |l| (l.color, l.background));
        let link = look.and_then(|l| l.link.clone());
        let object = image.map(|i| i.room.0);
        rise = image.map_or(rise, |i| i.room.1);
        out.push(TextSpan { range, font, color, background, link, rise, object });
    };
    let mut images = b.images.iter().peekable();
    let none = [(b.text.len()..b.text.len(), None)];
    let mut at = 0;
    for (range, look) in b.spans.iter().map(|s| (s.range.clone(), Some(&*s.look))).chain(none) {
        // What is between spans, and then the span.
        for (end, look) in [(range.start, None), (range.end, look)] {
            while let Some(i) = images.next_if(|i| i.at < end) {
                push(at..i.at, look, None);
                at = i.at + '\u{fffc}'.len_utf8();
                push(i.at..at, look, Some(i));
            }
            push(at..end, look, None);
            at = end;
        }
    }
    out
}

/// Draws rules and what belongs to tables. What has no colour takes the text's.
pub fn paint(shapes: &[Shape], from: Point, ink: Color, list: &mut DisplayList) {
    for s in shapes {
        let color = s.color.unwrap_or(ink);
        list.cmds.push(Cmd::from(RectCmd {
            rect: Rect { x: from.x + s.rect.x, y: from.y + s.rect.y, ..s.rect },
            radii: [0.0; 4],
            fill: Paint::Solid(if s.border > 0.0 { Color::TRANSPARENT } else { color }),
            border: s.border,
            border_color: color,
            antialias: false,
        }));
    }
}

impl Page {
    fn add(&mut self, other: &Self, at: Point) {
        let moved = |r: Rect| Rect { x: r.x + at.x, y: r.y + at.y, ..r };
        self.shapes.extend(other.shapes.iter().map(|s| Shape { rect: moved(s.rect), ..*s }));
        self.pictures.extend(other.pictures.iter().map(|(i, r)| (*i, moved(*r))));
        let part = |p: &Part| Part {
            at: Point::new(p.at.x + at.x, p.at.y + at.y),
            layout: p.layout.clone(),
            block: p.block,
            cell: p.cell.as_ref().map(|c| Box::new(moved(**c))),
        };
        self.parts.extend(other.parts.iter().map(part));
    }
}

impl Document {
    /// The table that starts with a block. Those that it is in come before `from`.
    pub fn table_at(&self, block: usize, from: usize) -> Option<usize> {
        let at = from + self.tables[from..].partition_point(|t| t.blocks.start < block);
        self.tables.get(at).filter(|t| t.blocks.start == block).map(|_| at)
    }
}

impl<'a> Placer<'a> {
    pub fn new(doc: &'a Document, t: &'a dyn TextEngine, s: &'a Setting<'a>) -> Self {
        Self { doc, t, s, first_image: Vec::new(), marks: Vec::new(), last_mark: RefCell::default() }
    }

    /// Without a width, what is aligned is aligned in the widest line.
    pub fn goes_by_widest(&self) -> bool {
        let aligned = || self.doc.blocks.is_aligned() || self.doc.tables.iter().any(|t| t.align.is_some());
        self.s.width.is_none() && (self.s.align != HAlign::Start || aligned())
    }

    /// Numbers the items and pictures of the blocks that come next, after so many pictures and items of each list.
    /// Gives how many pictures there are then.
    pub fn count(&mut self, blocks: Range<usize>, mut images: usize, items: &mut [usize]) -> usize {
        self.marks.clear();
        self.first_image.clear();
        for (i, b) in blocks.clone().zip(self.doc.blocks.range(blocks)) {
            self.marks.extend(self.doc.mark(b, items).map(|m| (i, m)));
            if !b.images.is_empty() {
                self.first_image.push((i, images));
                images += b.images.len();
            }
        }
        images
    }

    /// Places some of the blocks, with the tables among them from `tables` on.
    fn flow(&self, blocks: Range<usize>, tables: usize, width: Option<f64>) -> Page {
        let (mut page, mut at, mut i) = (Page::default(), At::default(), blocks.start);
        while i < blocks.end {
            i = self.step(&mut page, &mut at, i, &blocks, tables, width, Known::Nothing);
        }
        page.size.h = at.y;
        page
    }

    /// Places a paragraph or a table, and gives the block after it.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &self,
        page: &mut Page,
        at: &mut At,
        i: usize,
        blocks: &Range<usize>,
        tables: usize,
        width: Option<f64>,
        known: Known,
    ) -> usize {
        if let Some(index) = self.doc.table_at(i, tables) {
            let inner = match known {
                Known::Table(page) => page,
                _ => Rc::new(self.table_in(index, width)),
            };
            let table = &self.doc.tables[index];
            let [above, right, under, left] = table.margins;
            let free = width.map_or(0.0, |w| ((w - left - right).max(0.0) - inner.size.w).max(0.0));
            let shift = match table.align {
                Some(HAlign::Right) => free,
                Some(HAlign::Center) => free / 2.0,
                _ => 0.0,
            };
            page.natural_width = page.natural_width.max(inner.natural_width + left + right);
            page.size.w = page.size.w.max(inner.size.w + left + right);
            at.y += above;
            let height = inner.size.h;
            page.tables.push((table.blocks.clone(), Rect::new(left + shift, at.y, inner.size.w, height)));
            page.add(&inner, Point::new(left + shift, at.y));
            at.y += height + under;
            (at.below, at.after_table) = (0.0, true);
            return table.blocks.end;
        }
        let b = &self.doc.blocks[i];
        let layout = || match (known, self.s.far) {
            (Known::Paragraph(l), _) => l,
            (_, Some(far)) if b.images.is_empty() => far(b, width),
            _ => self.t.layout(&self.s.request(b, &self.doc.base, width, &|font| self.t.metrics(font))),
        };
        let is_empty = b.text.is_empty() && !b.rule;
        // An empty paragraph beside a table takes no room. Before one its margin does.
        if is_empty && (at.after_table || i + 1 < blocks.end && self.doc.table_at(i + 1, tables).is_some()) {
            if !at.after_table {
                at.y += b.top.max(at.below);
            }
            let l = layout();
            if i == blocks.start {
                page.baseline = l.lines().first().map_or(0.0, |l| l.baseline);
            }
            // Nothing to draw, but the caret can go there.
            page.parts.push(Part { at: Point::new(0.0, at.y), layout: l, block: Some(i as u32), cell: None });
            (at.below, at.after_table) = (0.0, false);
            return i + 1;
        }
        at.after_table = false;
        if i > blocks.start {
            at.y += b.top.max(at.below);
        }
        at.below = b.bottom;
        at.y += self.paragraph(page, i, layout(), width, at.y, i == blocks.start);
        i + 1
    }

    /// Gives its height.
    fn paragraph(
        &self,
        page: &mut Page,
        index: usize,
        l: Rc<dyn TextLayout>,
        width: Option<f64>,
        y: f64,
        is_first: bool,
    ) -> f64 {
        let b = &*self.doc.blocks[index];
        let left = b.left + INDENT * b.depth as f64;
        let part = |l| Part { at: Point::new(left, y), layout: l, block: Some(index as u32), cell: None };
        let Some(first) = l.lines().first() else {
            page.parts.push(part(l));
            return 0.0;
        };
        if is_first {
            (page.baseline, page.right_to_left) = (first.baseline - first.rect.y, first.right_to_left);
        }
        page.natural_width = page.natural_width.max(l.natural_width() + left + b.right);
        page.size.w = page.size.w.max(l.size().w + left + b.right);
        if let Ok(n) = self.marks.binary_search_by_key(&index, |m| m.0) {
            let (_, m) = &self.marks[n];
            let look = b.spans.first().filter(|s| s.range.start == 0).map(|s| &s.look);
            let font = look.or(b.blank.as_ref().filter(|_| b.text.is_empty())).map_or(self.s.font, |l| &l.font);
            self.mark(page, m, font, Point::new(left, y + first.baseline));
        }
        let first_image = self.first_image.binary_search_by_key(&index, |i| i.0).map_or(0, |n| self.first_image[n].1);
        for (n, (_, rect)) in if b.images.is_empty() { Vec::new() } else { l.objects() }.into_iter().enumerate() {
            let line = l.lines().iter().find(|l| l.range.contains(&b.images[n].at)).map_or(rect, |l| l.rect);
            let down = match b.images[n].stand {
                Stand::Bottom => rect.y,
                Stand::Middle => line.y + (line.h - rect.h) / 2.0,
                Stand::Top => line.y,
            };
            page.pictures.push((first_image + n, Rect { x: left + rect.x, y: y + down, ..rect }));
        }
        let height = l.lines().last().map_or(0.0, |l| l.rect.bottom());
        if b.rule {
            let rect = Rect::new(left, y + height / 2.0 - 1.0, width.unwrap_or(0.0) - left - b.right, 2.0);
            page.shapes.push(Shape::filled(rect, None));
        }
        page.parts.push(part(l));
        height
    }

    /// Draws an item's mark left of `at`, its text's start on the baseline.
    fn mark(&self, page: &mut Page, m: &Mark, font: &FontSpec, at: Point) {
        let mut last = self.last_mark.borrow_mut();
        if last.as_ref().is_none_or(|l| l.0 != *m || l.1 != *font) {
            let sign = match m {
                Mark::Disc => "\u{2022}",
                Mark::Circle => "\u{25e6}",
                Mark::Square => "\u{25aa}",
                Mark::Text(s) => s,
            };
            let l = self.t.layout(&TextRequest::new(sign, font.clone()));
            let up = l.lines().first().map_or(0.0, |l| l.baseline);
            let from = Point::new(-self.t.advance(" ", font) - l.size().w, -up);
            *last = Some((m.clone(), font.clone(), from, l));
        }
        if let Some((_, _, from, l)) = &*last {
            page.parts.push(Part::new(Point::new(at.x + from.x, at.y + from.y), l.clone()));
        }
    }

    /// A table that is to go in a width, from its own top left.
    pub fn table_in(&self, index: usize, width: Option<f64>) -> Page {
        let t = &self.doc.tables[index];
        let room = width.map(|w| (w - t.margins[3] - t.margins[1]).max(0.0));
        let frame = Frame::new(t);
        let paddings: Vec<[f64; 4]> = t.cells.iter().map(|c| c.padding.map(|p| p.unwrap_or(t.padding))).collect();
        let mut sizes = vec![[0.0f64; 2]; t.columns.len()];
        for (c, p) in t.cells.iter().zip(&paddings) {
            let least = self.flow(c.blocks.clone(), index + 1, Some(0.0)).size.w;
            let natural = self.flow(c.blocks.clone(), index + 1, None).natural_width;
            let [mut least, mut natural] = [least, natural].map(|w| w.ceil().max(1.0) + p[1] + p[3]);
            // A wide one asks each of its columns for the same part of what is still to have.
            for (n, s) in sizes[c.column..c.column + c.columns].iter_mut().enumerate() {
                let rest = (c.columns - n) as f64;
                *s = [s[0].max(least / rest), s[1].max(natural / rest)];
                (least, natural) = (least - s[0], natural - s[1]);
            }
        }
        let widths = grid::columns(t, &frame, &sizes, room);
        let across = frame.across(widths.len());
        let mut page = Page { natural_width: across, ..Page::default() };
        page.natural_width += grid::columns(t, &frame, &sizes, None).iter().sum::<f64>();
        page.size.w = across + widths.iter().sum::<f64>();

        let reach = |all: &[f64]| all.iter().sum::<f64>() + frame.gap * all.len().saturating_sub(1) as f64;
        let cells = t.cells.iter().zip(&paddings);
        let inside: Vec<Page> = cells
            .clone()
            .map(|(c, p)| {
                let w = reach(&widths[c.column..c.column + c.columns]) - p[1] - p[3];
                self.flow(c.blocks.clone(), index + 1, Some(w))
            })
            .collect();
        let mut heights = vec![0.0f64; t.rows];
        // The last row makes up for a cell that covers several.
        let mut order: Vec<usize> = (0..inside.len()).collect();
        order.sort_by_key(|i| t.cells[*i].row + t.cells[*i].rows);
        for i in order {
            let (c, last) = (&t.cells[i], t.cells[i].row + t.cells[i].rows - 1);
            let short = inside[i].size.h.ceil() + paddings[i][0] + paddings[i][2] - reach(&heights[c.row..=last]);
            heights[last] += short.max(0.0);
        }
        page.size.h = frame.first[1] + reach(&heights) + frame.last;
        page.size.h = page.size.h.max(t.height);

        let starts = |first: f64, all: &[f64]| -> Vec<f64> {
            let next = |at: &mut f64, size: &f64| Some(std::mem::replace(at, *at + size + frame.gap));
            all.iter().scan(first, next).collect()
        };
        let (lefts, tops) = (starts(frame.first[0], &widths), starts(frame.first[1], &heights));
        let whole = Rect::new(0.0, 0.0, page.size.w, page.size.h);
        if let Some(color) = t.background {
            page.shapes.push(Shape::filled(whole, Some(color)));
        }
        let boxes: Vec<Rect> = t
            .cells
            .iter()
            .map(|c| {
                let w = reach(&widths[c.column..c.column + c.columns]);
                Rect::new(lefts[c.column], tops[c.row], w, reach(&heights[c.row..c.row + c.rows]))
            })
            .collect();
        for (((c, p), area), mut page_of) in cells.zip(&boxes).zip(inside) {
            let inner = Rect::new(area.x + p[3], area.y + p[0], area.w - p[1] - p[3], area.h - p[0] - p[2]);
            let free = inner.h - page_of.size.h;
            let down = match c.stand {
                Some(Stand::Bottom) => free,
                Some(Stand::Middle) => free / 2.0,
                _ => 0.0,
            };
            if let Some(color) = c.background {
                // Behind the text only, as Qt Quick has it.
                let behind = Rect { y: inner.y + down, h: page_of.size.h, ..inner };
                page.shapes.push(Shape::filled(behind, Some(color)));
            }
            for part in &mut page_of.parts {
                part.cell.get_or_insert_with(|| Box::new(Rect { x: -p[3], y: -p[0] - down, ..*area }));
            }
            page.add(&page_of, Point::new(inner.x, inner.y + down));
        }
        let b = t.border;
        if b > 0.0 {
            let line = |rect: Rect| Shape { rect, border: b, color: Some(t.border_color) };
            if !t.collapse {
                page.shapes.push(line(whole));
            }
            for area in &boxes {
                let (out, more) = if t.collapse { (1.5 * b, b + frame.gap) } else { (b, 2.0 * b) };
                page.shapes.push(line(Rect::new(area.x - out, area.y - out, area.w + more, area.h + more)));
            }
        }
        page
    }
}
