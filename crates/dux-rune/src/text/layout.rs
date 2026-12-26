//! Lines of shaped text.

use std::any::Any;
use std::cell::{OnceCell, RefCell};
use std::ops::Range;
use std::rc::Rc;

use dux_scene::{
    Affinity, Color, Elide, HAlign, LineHeight, Point, Rect, Size, TextLayout, TextLine, TextRequest, TextSpan,
    TextWrap,
};

use rune_text_raster::raster::synthetic_bold;
use smallvec::SmallVec;

use super::fonts::{Face, UNIT, px, to_units};
use super::shape::{Glyph, Run, Shaped, flag};

/// A stretch of one run on one line, or a tab.
#[derive(Clone, Debug)]
pub struct Piece {
    pub run: u32,
    pub clusters: Range<u32>,
    /// From the line's left, in [`UNIT`]s, as is `w`.
    pub x: i32,
    pub w: i32,
    /// Odd when it reads right to left: the run's, or the paragraph's for the spaces that hang.
    level: u8,
    /// How many of the line's gaps come before it, when it is justified.
    gaps: u32,
}

/// What [`TextLine`] doesn't tell of a line.
#[derive(Debug)]
pub struct Row {
    /// Left to right.
    pieces: Range<u32>,
    clusters: Range<u32>,
    /// Where the spaces start that hang past the edge.
    shown: u32,
    /// Of its fonts, without the line height.
    pub height: f64,
    /// What the last glyph's ink adds to the line's width.
    tail: i32,
    spread: Option<Spread>,
}

/// The gaps that justify a line.
#[derive(Clone, Copy, Debug)]
struct Spread {
    each: i32,
    count: u32,
    /// This many at the end are 1/64 px wider, for what is left over.
    wider: u32,
    /// After each letter, for a line without spaces.
    letters: bool,
}

impl Spread {
    fn takes(&self, s: &Shaped, c: u32) -> bool {
        if self.letters {
            s.flags(c + 1) & flag::INSIDE == 0
        } else {
            s.flags(c) & (flag::SPACE | flag::TAB) == flag::SPACE
        }
    }

    fn gap(&self, i: u32) -> i32 {
        if i >= self.count { 0 } else { self.each + i32::from(i + self.wider >= self.count) }
    }
}

/// The line with an ellipsis, which is shaped apart.
#[derive(Debug)]
struct Cut {
    line: usize,
    shaped: Rc<Shaped>,
    /// Bytes: of the source where it starts, that it keeps before the ellipsis, and of the source where it goes on.
    start: usize,
    keep: usize,
    resume: usize,
    inserted: usize,
}

/// Preserve the joining forms on either side of an elided range.
/// Combining marks between the letters do not interrupt a connection.
fn joins_at(text: &str, at: usize) -> bool {
    use icu_properties::{CodePointMapData, props::JoiningType as J};
    if at == 0 || at == text.len() || text.as_bytes()[at - 1].is_ascii() || text.as_bytes()[at].is_ascii() {
        return false;
    }
    let joining = CodePointMapData::<J>::new();
    let kind = |c| joining.get(c);
    let visible = |j: &J| *j != J::Transparent;
    matches!(text[..at].chars().rev().map(kind).find(visible), Some(J::DualJoining | J::LeftJoining | J::JoinCausing))
        && matches!(text[at..].chars().map(kind).find(visible), Some(J::DualJoining | J::RightJoining | J::JoinCausing))
}

/// Breaks a line inside a paragraph, also in a document.
const LINE: char = '\u{2028}';

/// Lays out a text of its own, for the line with the ellipsis.
pub type Reshape<'a> = &'a dyn Fn(String, Vec<TextSpan>) -> Rc<Shaped>;

/// How a text was laid out: what a request says besides the text, its font and its spans.
#[derive(Debug, PartialEq)]
struct How {
    width: Option<f64>,
    wrap: TextWrap,
    elide: Elide,
    align: HAlign,
    integer_metrics: bool,
    /// Unless all of it is as usual.
    rare: Option<Box<Rare>>,
}

#[derive(Clone, Debug, PartialEq)]
struct Rare {
    height: Option<f64>,
    max_lines: Option<usize>,
    line_height: LineHeight,
    /// The indent, tab stops, scale, and objects' leading.
    sizes: [f64; 4],
    document: bool,
    leading: bool,
}

impl Rare {
    const USUAL: Self = Self {
        height: None,
        max_lines: None,
        line_height: LineHeight::Proportional(1.0),
        sizes: [0.0, 80.0, 1.0, 0.0],
        document: false,
        leading: false,
    };

    fn of(r: &TextRequest) -> Self {
        Self {
            height: r.height,
            max_lines: r.max_lines,
            line_height: r.line_height,
            sizes: [r.indent, r.tab_stop, r.scale, r.object_leading],
            document: r.document,
            leading: r.leading,
        }
    }
}

impl How {
    fn of(r: &TextRequest) -> Self {
        let rare = Some(Rare::of(r)).filter(|rare| *rare != Rare::USUAL).map(Box::new);
        let TextRequest { width, wrap, elide, align, integer_metrics, .. } = *r;
        Self { width, wrap, elide, align, integer_metrics, rare }
    }

    fn is_of(&self, r: &TextRequest) -> bool {
        (self.width, self.wrap, self.elide, self.align, self.integer_metrics)
            == (r.width, r.wrap, r.elide, r.align, r.integer_metrics)
            && *self.rare.as_deref().unwrap_or(&Rare::USUAL) == Rare::of(r)
    }
}

pub struct Layout {
    pub shaped: Rc<Shaped>,
    how: How,
    cut: Option<Box<Cut>>,
    pub lines: SmallVec<[TextLine; 1]>,
    pub rows: SmallVec<[Row; 1]>,
    pub pieces: SmallVec<[Piece; 1]>,
    pub size: Size,
    pub natural: f64,
    pub truncated: bool,
    /// Lines that aren't there any more were this wide.
    widest: f64,
    ink: OnceCell<Rect>,
    pub(super) again: RefCell<Option<Box<super::again::Again>>>,
    pub(super) scales: super::stretch::Scales,
}

impl std::fmt::Debug for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Layout").field("text", &self.shaped.text).field("lines", &self.lines).finish_non_exhaustive()
    }
}

/// Toward zero, as Qt turns a real number into its fixed point.
fn fixed(v: f64) -> i32 {
    (v * UNIT) as i32
}

#[derive(Clone, Copy)]
struct Breaker<'a> {
    shaped: &'a Shaped,
    /// In [`UNIT`]s.
    tab: i32,
    width: i32,
    wrap: TextWrap,
    /// A line feed ends a paragraph of a document, not just a line.
    blocks: bool,
}

impl Breaker<'_> {
    /// Where `line` ends without the spaces that don't count in front of a line break. They do at a paragraph's end.
    fn counted(&self, line: &Range<u32>) -> u32 {
        let s = self.shaped;
        let mut end = line.end;
        if end == s.len()
            || s.flags(end) & flag::NEWLINE == 0
            || self.blocks && !s.text[s.byte(end)..].starts_with(LINE)
        {
            return end;
        }
        while end > line.start && s.flags(end - 1) & (flag::SPACE | flag::TAB) == flag::SPACE {
            end -= 1;
        }
        end
    }

    /// The width of a paragraph on one line.
    fn whole(&self, p: &Range<u32>) -> i32 {
        let shown = p.start..self.counted(p);
        self.width(shown.clone()) + self.tail(&shown)
    }

    fn after_tab(&self, x: i32) -> i32 {
        if self.tab <= 0 { x } else { (x / self.tab + 1) * self.tab }
    }

    /// The width of `c` laid out from a line's start.
    fn width(&self, c: Range<u32>) -> i32 {
        if !self.shaped.tabs {
            return self.shaped.width(c);
        }
        let mut x = 0;
        for i in c {
            x = if self.shaped.flags(i) & flag::TAB != 0 { self.after_tab(x) } else { x + self.shaped.width(i..i + 1) };
        }
        x
    }

    fn tail(&self, c: &Range<u32>) -> i32 {
        if c.is_empty() { 0 } else { self.shaped.tail(c.end) }
    }

    /// The end of the line that starts at `line.start`: at most `line.end`.
    fn next(&self, line: Range<u32>) -> u32 {
        let s = self.shaped;
        let words = matches!(self.wrap, TextWrap::Word | TextWrap::WordOrAnywhere);
        let anywhere = matches!(self.wrap, TextWrap::Anywhere | TextWrap::WordOrAnywhere);
        let (mut c, mut x, mut fits) = (line.start, 0, None);
        while c < line.end {
            let flags = s.flags(c);
            if words && c > line.start && flags & flag::BREAK != 0 {
                fits = Some(c);
            }
            let end = s.unit_end(c);
            if flags & flag::SPACE != 0 {
                // Spaces hang past the edge.
                x = if flags & flag::TAB != 0 { self.after_tab(x) } else { x + s.width(c..end) };
                c = end;
                continue;
            }
            x += s.width(c..end);
            let ends = end == line.end || !words || s.flags(end) & (flag::BREAK | flag::SPACE) != 0;
            if x > self.width || ends && x + s.tail(end) > self.width {
                if let Some(at) = fits {
                    return at;
                }
                if words && anywhere {
                    // Nothing before this word to break at: inside it then.
                    return Breaker { wrap: TextWrap::Anywhere, ..*self }.next(line);
                }
                if anywhere && c > line.start {
                    return c;
                }
                if anywhere {
                    // Even then the spaces after it hang.
                    c = end;
                    while c < line.end && s.flags(c) & flag::SPACE != 0 {
                        c = s.unit_end(c);
                    }
                    return c;
                }
                // A word wider than the line keeps it to itself.
                let mut c = end;
                while c < line.end && s.flags(c) & flag::BREAK == 0 {
                    c = s.unit_end(c);
                }
                return c;
            }
            c = end;
        }
        line.end
    }
}

/// The line that would come next when no more fit, or the last one that did.
#[derive(Clone)]
struct Last {
    line: Range<u32>,
    paragraph: Range<u32>,
    y: f64,
}

/// The box around boxes, by their edges.
#[derive(Default)]
struct Union(Option<[f64; 4]>);

impl Union {
    fn add(&mut self, r: [f64; 4]) {
        self.0 = Some(self.0.map_or(r, |b| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]));
    }

    fn rect(&self) -> Rect {
        self.0.map_or(Rect::default(), |[x0, y0, x1, y1]| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

impl Layout {
    /// Whether `req`, for a font with this hash, asks for this.
    pub fn is_of(&self, req: &TextRequest, font: u64) -> bool {
        self.how.is_of(req) && self.shaped.is_of(&req.text, font, &req.spans)
    }

    pub fn weight(&self) -> usize {
        let cut = self.cut.as_ref().map_or(0, |c| c.shaped.weight());
        size_of::<Self>() + self.shaped.weight() + cut + self.lines.len() * 130 + self.pieces.len() * 28
    }

    pub fn new(shaped: Rc<Shaped>, req: &TextRequest, reshape: Reshape<'_>) -> Self {
        let s = &*shaped;
        let breaker = Breaker {
            shaped: s,
            tab: fixed(req.tab_stop),
            width: req.width.map_or(i32::MAX, |w| fixed(w.clamp(0.0, 1e7))),
            wrap: if req.width.is_some() { req.wrap } else { TextWrap::None },
            blocks: req.leading,
        };
        let mut out = Self {
            how: How::of(req),
            cut: None,
            lines: SmallVec::with_capacity(s.paragraphs.len()),
            rows: SmallVec::with_capacity(s.paragraphs.len()),
            pieces: SmallVec::with_capacity(s.paragraphs.len()),
            size: Size::default(),
            natural: 0.0,
            truncated: false,
            widest: 0.0,
            ink: OnceCell::new(),
            again: RefCell::default(),
            scales: Default::default(),
            shaped: shaped.clone(),
        };
        // Tabs reach the stops of the line they wrapped to and a break shows its hyphen, also in Qt's `implicitWidth`.
        let by_line = s.tabs || s.soft;
        let indent = fixed(req.indent);
        let indented = Breaker { width: breaker.width.saturating_sub(indent).max(0), ..breaker };
        let mut natural = s.natural.get().filter(|(_, blocks)| *blocks == breaker.blocks).map(|(w, _)| w);
        if natural.is_none() && !by_line {
            natural = s.paragraphs.iter().map(|p| breaker.whole(p)).max();
            s.natural.set(natural.map(|w| (w, breaker.blocks)));
        }
        if indent != 0 && !by_line {
            let width = |(i, p): (usize, &Range<u32>)| breaker.whole(p) + if i == 0 { indent } else { 0 };
            natural = s.paragraphs.iter().enumerate().map(width).max();
        }
        let eliding = req.width.is_some() && req.elide != Elide::None;
        let (first, rest) = (s.paragraphs.first(), s.paragraphs.get(1..).unwrap_or_default());
        // One line, if with a line break after it.
        if let Some(all) = first.filter(|_| rest.is_empty() || rest.len() == 1 && rest[0].is_empty())
            && eliding
            && breaker.wrap == TextWrap::None
        {
            let all = all.clone();
            let natural = natural.unwrap_or_else(|| breaker.whole(&all));
            if natural > breaker.width {
                out.truncated = true;
                // What only draws past its own width stays as it is.
                if breaker.width(all.clone()) <= breaker.width {
                    out.add_line(&breaker, all.clone(), all.end, 0.0, req);
                } else {
                    out.elide(&breaker, req, reshape, 0.0, all.clone(), all, req.elide);
                }
                if let [empty] = rest {
                    let y = out.lines[0].rect.h;
                    out.add_line(&breaker, empty.clone(), empty.end, y, req);
                }
                out.finish(req, natural);
                return out;
            }
        }
        let limit = req.max_lines.unwrap_or(usize::MAX).max(1);
        // The height only counts when what it cuts gets an ellipsis.
        let bottom = req.height.filter(|_| eliding && req.elide == Elide::Right);
        let (mut y, mut last) = (0.0, None);
        let (mut by_height, mut unbroken) = (false, 0);
        'text: for paragraph in &s.paragraphs {
            let mut start = paragraph.start;
            let mut unwrapped = breaker.tail(paragraph);
            loop {
                if out.lines.len() == limit {
                    // The empty line after a last newline doesn't count.
                    out.truncated = start < s.len();
                    break 'text;
                }
                let whole = start..paragraph.end;
                let breaker = if out.lines.is_empty() { indented } else { breaker };
                let end = if breaker.wrap == TextWrap::None { paragraph.end } else { breaker.next(whole) };
                let advance = out.add_line(&breaker, start..end, paragraph.end, y, req);
                if bottom.is_some_and(|b| y + advance > b) && out.lines.len() > 1 {
                    out.drop_line();
                    (out.truncated, by_height) = (true, true);
                    break 'text;
                }
                if by_line {
                    let counted = if end == paragraph.end { breaker.counted(&(start..end)) } else { end };
                    unwrapped += breaker.width(start..counted) + if end < paragraph.end { s.hyphen(end) } else { 0 };
                    unbroken = unbroken.max(unwrapped);
                }
                last = Some(Last { line: start..end, paragraph: paragraph.clone(), y });
                y += advance;
                start = end;
                if start >= paragraph.end {
                    break;
                }
            }
        }
        let mut natural = natural.unwrap_or(unbroken);
        // A last word too wide for the last line allowed gets an ellipsis too.
        if let Some(last) = last.as_ref().filter(|_| eliding && req.elide == Elide::Right && out.lines.len() == limit) {
            out.truncated |= breaker.wrap != TextWrap::None && breaker.width(last.line.clone()) > breaker.width;
        }
        if let Some(last) = last.filter(|_| out.truncated) {
            let cut = eliding && req.elide == Elide::Right;
            if !by_height && !by_line {
                natural = out.natural_until(&breaker, &last, cut);
            }
            if cut {
                out.elide_last(&breaker, req, reshape, &last, by_height);
            }
        }
        out.finish(req, natural);
        out
    }

    /// Qt's `implicitWidth` of a text whose lines were limited: that of the paragraphs it got to, and of a paragraph
    /// it only got the first line of, that line.
    fn natural_until(&self, b: &Breaker<'_>, last: &Last, eliding: bool) -> i32 {
        let before = b.shaped.paragraphs.iter().take_while(|p| p.start < last.paragraph.start);
        let before = before.map(|p| b.whole(p)).max();
        let own = if last.line.start > last.paragraph.start || b.wrap == TextWrap::None {
            b.whole(&last.paragraph)
        } else {
            // The line that gets an ellipsis breaks anywhere.
            let end = if eliding {
                Breaker { wrap: TextWrap::Anywhere, ..*b }.next(last.paragraph.clone())
            } else {
                last.line.end
            };
            b.whole(&(last.line.start..end))
        };
        before.map_or(own, |w| w.max(own))
    }

    /// Ends the last line that fits in an ellipsis, if Qt does.
    fn elide_last(&mut self, b: &Breaker<'_>, req: &TextRequest, reshape: Reshape<'_>, last: &Last, by_height: bool) {
        let s = b.shaped;
        // What is left only gets one if it wouldn't fit on a single line.
        if b.width(last.line.start..s.len()) <= b.width {
            return;
        }
        // Nor what has room for one letter only.
        let anywhere = Breaker { wrap: TextWrap::Anywhere, ..*b };
        let fit = anywhere.next(last.line.start..last.paragraph.end);
        if fit == last.line.start + 1 {
            return;
        }
        let mut source = last.line.start..last.paragraph.end;
        let hidden = source.clone();
        // On a line limited by maximumLineCount Qt breaks anywhere before
        // eliding. Spaces hanging at that break do not precede the ellipsis.
        if !by_height && fit < source.end {
            source.end = fit;
            while source.end > source.start && s.flags(source.end - 1) & flag::SPACE != 0 {
                source.end -= 1;
            }
        }
        if let Some((row, line)) = self.rows.last().zip(self.lines.last()).filter(|_| by_height) {
            // The words of the line itself. Qt still counts what they were wide.
            source.end = row.shown;
            self.widest = line.rect.w;
        }
        self.elide(b, req, reshape, last.y, source, hidden, Elide::Right);
    }

    /// Lays `source` out on a line at `y` as what fits of it and an ellipsis, in place of the line there, if any. The
    /// ellipsis stands for the rest of `hidden`.
    #[allow(clippy::too_many_arguments)]
    fn elide(
        &mut self,
        b: &Breaker<'_>,
        req: &TextRequest,
        reshape: Reshape<'_>,
        y: f64,
        source: Range<u32>,
        hidden: Range<u32>,
        mode: Elide,
    ) {
        let s = b.shaped;
        let ellipsis = s.font.ellipsis();
        let dots = reshape(ellipsis.into(), Vec::new());
        let room = b.width - dots.width(0..dots.len());
        if room < 0 && !self.lines.is_empty() {
            return;
        }
        let (mut left, mut right) = (source.start, source.end);
        let mut x = 0;
        // Qt counts a ligature for its first letter, and a tab for a whole stop wherever it starts.
        let letter = |c: u32| match s.flags(c) {
            f if f & flag::INSIDE != 0 => 0,
            f if f & flag::TAB != 0 => b.after_tab(0),
            _ => s.width(c..s.unit_end(c).min(source.end).max(c + 1)),
        };
        // Letter by letter from the sides that stay. In the middle, one goes from each at a time.
        while left < right {
            let from_left = if mode == Elide::Left { 0 } else { 1 };
            let from_right = if mode == Elide::Right { 0 } else { 1 };
            if right - left < from_left + from_right {
                break;
            }
            for c in (left..left + from_left).chain(right - from_right..right) {
                x += letter(c);
            }
            if x >= room {
                break;
            }
            left += from_left;
            right -= from_right;
        }
        if mode == Elide::Right {
            right = hidden.end;
        }
        let byte = |c: u32| s.byte(c);
        let (start, resume, end) = (byte(source.start), byte(right), byte(hidden.end));
        let keep = byte(left) - start;
        let shown = room >= 0;
        let join_left = if keep != 0 && joins_at(&s.text, start + keep) { "\u{200d}" } else { "" };
        let join_right = if resume < end && joins_at(&s.text, resume) { "\u{200d}" } else { "" };
        let inserted = join_left.len() + ellipsis.len() + join_right.len();
        let text = if shown {
            format!("{}{join_left}{ellipsis}{join_right}{}", &s.text[start..start + keep], &s.text[resume..end])
        } else {
            String::new()
        };
        let mut spans = Vec::new();
        for span in s.spans.list.iter().filter(|_| shown) {
            let r = &span.range;
            // The part before the ellipsis and the part after it.
            let before = r.start.max(start)..r.end.min(start + keep);
            let after = r.start.max(resume)..r.end.min(end);
            // Keep each joiner in the same shaping run as its letter.
            if !before.is_empty() {
                let extra = if before.end == start + keep { join_left.len() } else { 0 };
                spans.push(TextSpan { range: before.start - start..before.end - start + extra, ..span.clone() });
            }
            if !after.is_empty() {
                let extra = if after.start == resume { join_right.len() } else { 0 };
                let to = keep + inserted;
                spans.push(TextSpan {
                    range: after.start - resume + to - extra..after.end - resume + to,
                    ..span.clone()
                });
            }
        }
        spans.sort_by_key(|s| s.range.start);
        let shaped = reshape(text, spans);
        if !self.lines.is_empty() {
            self.drop_line();
        }
        let b = Breaker { shaped: &shaped, ..*b };
        self.add_line(&b, 0..shaped.len(), shaped.len(), y, req);
        let line = self.lines.len() - 1;
        self.lines[line].range = start..end;
        self.cut = Some(Cut { line, shaped, start, keep, resume, inserted }.into());
    }

    fn drop_line(&mut self) {
        self.lines.pop();
        if let Some(row) = self.rows.pop() {
            self.pieces.truncate(row.pieces.start as usize);
        }
    }

    /// Adds the line `line` at `y`, of a paragraph that ends at `end`. Gives how far the next one is below it.
    fn add_line(&mut self, b: &Breaker<'_>, line: Range<u32>, end: u32, y: f64, req: &TextRequest) -> f64 {
        let s = b.shaped;
        let wrapped = line.end < end;
        let mut shown = line.start..b.counted(&line);
        // Spaces a line breaks after don't count. A tab does if it fits, and so do the spaces at the end of a
        // paragraph.
        let hang = b.wrap != TextWrap::None
            && (wrapped && s.flags(line.end - 1) & flag::TAB == 0 || b.width(line.clone()) > b.width);
        while hang && shown.end > line.start && s.flags(shown.end - 1) & flag::SPACE != 0 {
            shown.end -= 1;
        }
        // Nor does a letter's overhang in front of a last line's spaces that don't fit.
        let tail = if !wrapped && hang && shown.end < line.end { 0 } else { b.tail(&shown) };
        let mut width = b.width(shown.clone()) + tail;
        let mut spread = None;
        if req.align == HAlign::Justify && wrapped && width < b.width {
            let spaces = shown.clone().filter(|&c| s.flags(c) & (flag::SPACE | flag::TAB) == flag::SPACE).count();
            let letters = shown.clone().filter(|&c| s.flags(c) & flag::INSIDE == 0).count().saturating_sub(1);
            let count = if spaces > 0 { spaces } else { letters } as i32;
            if count > 0 {
                let free = b.width - width;
                let (each, wider) = (free / count, (free % count) as u32);
                spread = Some(Spread { each, count: count as u32, wider, letters: spaces == 0 });
                width = b.width;
            }
        }
        let hanging = b.width(line.clone()) - b.width(shown.clone());
        let from = self.pieces.len() as u32;
        let [ascent, descent, mut leading] = self.place(b, line.clone(), shown.end, spread, hanging, req);
        if !req.leading {
            leading = 0;
        }
        let whole = |h: i32| if req.integer_metrics { px(h).ceil() } else { px(h) };
        let height = whole(ascent + descent + leading.max(0));
        let advance = match req.line_height {
            LineHeight::Proportional(k) => whole(ascent + descent + leading) * k,
            LineHeight::Fixed(h) => h,
            LineHeight::Minimum(h) => whole(ascent + descent + leading).max(h),
            LineHeight::Distance(h) => whole(ascent + descent + leading) + h,
        };
        let (mut advance, mut down) = (advance, 0.0);
        if req.document {
            advance = px(fixed(advance));
            down = match req.line_height {
                // The baseline is at four fifths of it.
                LineHeight::Fixed(h) => px(fixed(h * 0.8) - ascent),
                LineHeight::Minimum(_) => advance - whole(ascent + descent + leading),
                _ => 0.0,
            };
        }
        let byte = |c: u32| s.byte(c);
        self.lines.push(TextLine {
            range: byte(line.start)..byte(line.end),
            rect: Rect::new(0.0, y + down, px(width), advance - down),
            baseline: px(fixed(y + down) + ascent),
            height: px(ascent + descent),
            right_to_left: s.right_to_left,
        });
        let pieces = from..self.pieces.len() as u32;
        self.rows.push(Row { pieces, clusters: line, shown: shown.end, height, tail, spread });
        advance
    }

    /// The sizes, and where the lines go sideways.
    fn finish(&mut self, req: &TextRequest, natural: i32) {
        self.lines.shrink_to_fit();
        self.rows.shrink_to_fit();
        self.pieces.shrink_to_fit();
        // A line height below the font's leaves the last line its room.
        if let (Some(last), Some(row)) = (self.lines.last_mut(), self.rows.last()) {
            self.size.h = last.rect.bottom();
            if !req.document || req.line_height == LineHeight::Proportional(1.0) {
                let room = (row.height - last.rect.h).max(0.0).trunc();
                last.rect.h += room;
                self.size.h += room;
            }
        }
        self.natural = px(natural);
        let indent = |i: usize| if i == 0 { req.indent } else { 0.0 };
        self.size.w = self.lines.iter().enumerate().map(|(i, l)| l.rect.w + indent(i)).fold(self.widest, f64::max);
        let room = req.width.unwrap_or(self.size.w);
        for (i, (line, row)) in self.lines.iter_mut().zip(&self.rows).enumerate() {
            let room = room - indent(i);
            let free = if row.spread.is_some() { 0.0 } else { room - (line.rect.w - px(row.tail)) };
            line.rect.x = match (req.align, line.right_to_left) {
                (HAlign::Left, _) | (HAlign::Start | HAlign::Justify, false) => 0.0,
                (HAlign::Right, _) | (HAlign::Start | HAlign::Justify, true) => free,
                (HAlign::Center, _) => px(fixed(free / 2.0)),
            };
            if !line.right_to_left {
                line.rect.x += indent(i);
            }
        }
    }

    /// Adds a line's pieces, left to right, and gives the ascent, descent and leading of its fonts.
    fn place(
        &mut self,
        b: &Breaker<'_>,
        line: Range<u32>,
        shown: u32,
        spread: Option<Spread>,
        hanging: i32,
        req: &TextRequest,
    ) -> [i32; 3] {
        let s = b.shaped;
        let from = self.pieces.len();
        let mut tallest: Option<[i32; 3]> = None;
        let (mut x, mut gaps) = (0, 0);
        let mut c = line.start;
        while c < line.end {
            let run = s.run_at(c);
            let r = &s.runs[run];
            // Spaces that hang past the end make no line higher.
            if c < shown || c == line.start {
                let t = tallest.unwrap_or_default();
                tallest = Some([0, 1, 2].map(|i| t[i].max(r.height[i])));
            }
            let (end, level) = if c < shown { (shown, r.level) } else { (line.end, s.right_to_left.into()) };
            let mut end = r.clusters.end.min(end);
            let mut w = None;
            if s.tabs {
                end = (c..end).find(|&i| s.flags(i) & flag::TAB != 0).unwrap_or(end);
                if end == c {
                    end = c + 1;
                    w = Some(b.after_tab(x) - x);
                }
            }
            let mut w = w.unwrap_or_else(|| s.width(c..end));
            let before = gaps;
            if let Some(spread) = &spread {
                for _ in (c..end).filter(|&c| spread.takes(s, c)) {
                    w += spread.gap(gaps);
                    gaps += 1;
                }
            }
            self.pieces.push(Piece { run: run as u32, clusters: c..end, x, w, level, gaps: before });
            x += w;
            c = end;
        }
        let mut above_break = 0;
        if s.flags(line.end) & flag::NEWLINE != 0 {
            // The line break counts with its own font.
            let (t, own) = (tallest.unwrap_or_default(), s.runs[s.run_at(line.end)].height);
            tallest = Some([0, 1, 2].map(|i| t[i].max(own[i])));
            above_break = own[0] + own[2];
        }
        if req.object_leading < 0.0
            && let Some(t) = &mut tallest
        {
            // It pulls the next line up, if the object is above the letters.
            let above = |p: &Piece| {
                let r = &s.runs[p.run as usize];
                let is_object = s.span(r).is_some_and(|s| s.object.is_some());
                r.height[0] + if is_object { to_units(req.object_leading) } else { r.height[2] }
            };
            let counted = |p: &&Piece| p.clusters.start < shown || p.clusters.start == line.start;
            t[2] = self.pieces[from..].iter().filter(counted).map(above).fold(above_break, i32::max) - t[0];
        }
        self.reorder(from);
        if s.right_to_left && hanging > 0 {
            // They hang past the left edge then.
            for p in &mut self.pieces[from..] {
                p.x -= hanging;
            }
        }
        tallest.unwrap_or_else(|| s.font.face.as_ref().map_or([0; 3], |f| f.height()))
    }

    /// From reading order to left to right (UAX #9, L2).
    fn reorder(&mut self, from: usize) {
        let Some(highest) = self.pieces[from..].iter().map(|p| p.level).max().filter(|&l| l > 0) else { return };
        let mut order: Vec<Piece> = self.pieces[from..].to_vec();
        for l in (1..=highest).rev() {
            let mut i = 0;
            while i < order.len() {
                let end = order[i..].iter().position(|p| p.level < l).map_or(order.len(), |n| i + n);
                order[i..end].reverse();
                i = end + 1;
            }
        }
        let mut x = 0;
        for p in &mut order {
            p.x = x;
            x += p.w;
        }
        self.pieces.truncate(from);
        self.pieces.extend(order);
    }

    /// The text `line` was shaped in: its own for the one with an ellipsis.
    pub fn text_of(&self, line: usize) -> &Shaped {
        match &self.cut {
            Some(cut) if cut.line == line => &cut.shaped,
            _ => &self.shaped,
        }
    }

    /// Where a cluster of `line` starts in the text. That of the ellipsis starts where the text it stands for does.
    pub fn byte(&self, line: usize, c: u32) -> usize {
        let b = self.text_of(line).byte(c);
        match &self.cut {
            Some(cut) if cut.line == line => {
                if b < cut.keep {
                    cut.start + b
                } else if b < cut.keep + cut.inserted {
                    cut.start + cut.keep
                } else {
                    b - cut.keep - cut.inserted + cut.resume
                }
            }
            _ => b,
        }
    }

    pub fn pieces_of(&self, line: usize) -> &[Piece] {
        let r = &self.rows[line].pieces;
        &self.pieces[r.start as usize..r.end as usize]
    }

    /// Calls `f` with each cluster of a piece of `line` and its left and right edges from the line's left, in
    /// [`UNIT`]s.
    pub fn clusters(&self, line: usize, p: &Piece, mut f: impl FnMut(u32, i32, i32)) {
        let s = self.text_of(line);
        let rtl = p.level & 1 != 0;
        let spread = self.rows[line].spread.as_ref();
        let mut gaps = p.gaps;
        let mut x = if rtl { p.x + p.w } else { p.x };
        for c in p.clusters.clone() {
            let mut w = if s.flags(c) & flag::TAB != 0 { p.w } else { s.width(c..c + 1) };
            if let Some(spread) = spread.filter(|spread| spread.takes(s, c)) {
                w += spread.gap(gaps);
                gaps += 1;
            }
            if rtl {
                x -= w;
                f(c, x, x + w);
            } else {
                f(c, x, x + w);
                x += w;
            }
        }
    }

    /// The left and right edges of a piece without the spaces that hang, if anything is left.
    pub fn shown(&self, line: usize, p: &Piece) -> Option<(i32, i32)> {
        let shown = self.rows[line].shown;
        if p.clusters.end <= shown {
            return (p.w > 0).then_some((p.x, p.x + p.w));
        }
        let mut edges: Option<(i32, i32)> = None;
        self.clusters(line, p, |c, x0, x1| {
            if c < shown {
                edges = Some(edges.map_or((x0, x1), |(a, b)| (a.min(x0), b.max(x1))));
            }
        });
        edges
    }

    /// The glyphs of a cluster on `line`: those of a soft hyphen only show where the line breaks.
    pub fn glyphs(&self, line: usize, c: u32) -> impl ExactSizeIterator<Item = Glyph> {
        let s = self.text_of(line);
        let hidden = s.flags(c) & flag::SOFT != 0 && (c + 1 != self.rows[line].clusters.end || s.hyphen(c + 1) == 0);
        let all = s.glyphs(c);
        let shown = if hidden { 0 } else { all.len() };
        all.take(shown)
    }

    /// Each glyph with the place of its pen.
    fn each_glyph(&self, mut f: impl FnMut(&Face, u32, Point)) {
        for (i, l) in self.lines.iter().enumerate() {
            let s = self.text_of(i);
            for p in self.pieces_of(i) {
                let run = &s.runs[p.run as usize];
                let baseline = l.baseline - s.span(run).map_or(0.0, |s| f64::from(s.rise));
                self.clusters(i, p, |c, x, _| {
                    for g in self.glyphs(i, c) {
                        let pen = Point::new(l.rect.x + px(x) + f64::from(g.x), baseline + f64::from(g.y));
                        f(&run.face, g.id, pen);
                    }
                });
            }
        }
    }

    /// The box Qt puts around the ink on macOS: a glyph's size counts from its left and top rounded up. Glyphs
    /// without ink count too, where their pen is.
    pub fn coretext_ink(&self) -> Rect {
        let mut all = Union::default();
        self.each_glyph(|face, glyph, pen| {
            let [x, y, w, h] = face.coretext_box(glyph).map(px);
            all.add([pen.x + x, pen.y + y, (pen.x + x).ceil() + w, pen.y + y.ceil() + h]);
        });
        all.rect()
    }

    /// The left and right edges of a cluster on `line`, and its level.
    fn edges(&self, line: usize, c: u32) -> Option<(i32, i32, u8)> {
        let p = self.pieces_of(line).iter().find(|p| p.clusters.contains(&c))?;
        let mut at = (0, 0);
        self.clusters(line, p, |i, x0, x1| {
            if i == c {
                at = (x0, x1);
            }
        });
        Some((at.0, at.1, p.level))
    }

    /// The line a position is on. A break belongs to the line after it, unless `affinity` says before.
    fn line_at(&self, pos: usize, affinity: Affinity) -> usize {
        let i = self.lines.partition_point(|l| l.range.start <= pos).saturating_sub(1);
        let soft = i > 0 && self.lines[i].range.start == pos && self.lines[i - 1].range.end == pos;
        if soft && affinity == Affinity::Before { i - 1 } else { i }
    }

    /// Where `pos` is on `line`, from the layout's left. Like Qt, the caret between two directions is beside the
    /// character that runs as its paragraph does. [`Affinity::Before`] always has it beside the one before.
    fn x_of(&self, line: usize, pos: usize, affinity: Affinity) -> f64 {
        let row = &self.rows[line];
        let next = row.clusters.start
            + partition(row.clusters.len() as u32, |i| self.byte(line, row.clusters.start + i + 1) <= pos);
        let before = (next > row.clusters.start).then(|| self.edges(line, next - 1)).flatten();
        let after = (next < row.clusters.end).then(|| self.edges(line, next)).flatten();
        let end = |(x0, x1, level): (i32, i32, u8)| if level & 1 != 0 { x0 } else { x1 };
        let start = |(x0, x1, level): (i32, i32, u8)| if level & 1 != 0 { x1 } else { x0 };
        let x = match (before, after) {
            (Some(b), Some(a))
                if affinity == Affinity::Before
                    || (b.2 ^ a.2) & 1 != 0 && (b.2 & 1 != 0) == self.lines[line].right_to_left =>
            {
                end(b)
            }
            (_, Some(a)) => start(a),
            (Some(b), None) => end(b),
            (None, None) => 0,
        };
        self.lines[line].rect.x + px(x)
    }

    /// The boxes on `line` of the clusters `wanted` takes, each as high as the line. Spaces that hang don't count.
    fn boxes(&self, line: usize, wanted: impl Fn(&Run, u32) -> bool, out: &mut Vec<Rect>) {
        let (s, l, row) = (self.text_of(line), &self.lines[line], &self.rows[line]);
        let from = out.len();
        for p in self.pieces_of(line) {
            let run = &s.runs[p.run as usize];
            self.clusters(line, p, |c, x0, x1| {
                if c >= row.shown || x0 == x1 || !wanted(run, c) {
                    return;
                }
                let (x0, x1) = (l.rect.x + px(x0), l.rect.x + px(x1));
                match out[from..].last_mut() {
                    Some(r) if r.right() == x0 => r.w = x1 - r.x,
                    Some(r) if r.x == x1 => (r.x, r.w) = (x0, r.right() - x0),
                    _ => out.push(Rect::new(x0, l.rect.y, x1 - x0, row.height)),
                }
            });
        }
    }

    /// The boxes behind the spans that name a background.
    pub fn backgrounds(&self, lines: Range<usize>) -> Vec<(Rect, Color)> {
        let mut out = Vec::new();
        let mut boxes = Vec::new();
        for line in lines {
            let s = self.text_of(line);
            for (i, span) in s.spans.list.iter().enumerate() {
                let Some(color) = span.background else { continue };
                self.boxes(line, |run, _| run.span == i as u32, &mut boxes);
                out.extend(boxes.drain(..).map(|r| (r, color)));
            }
        }
        out
    }

    /// Equal for the same glyphs of the same fonts.
    pub fn looks(&self) -> u64 {
        self.shaped.looks() ^ self.cut.as_ref().map_or(0, |c| c.shaped.looks().rotate_left(1))
    }

    /// The span at a point, if it is on one.
    fn span_at(&self, p: Point) -> Option<&TextSpan> {
        let line = self.lines.iter().position(|l| (l.rect.y..l.rect.y + l.height).contains(&p.y))?;
        let x = p.x - self.lines[line].rect.x;
        let piece = self.pieces_of(line).iter().find(|q| (px(q.x)..px(q.x + q.w)).contains(&x))?;
        let s = self.text_of(line);
        s.span(&s.runs[piece.run as usize])
    }
}

/// The width of a line of `s` with tab stops every `tab` pixels.
pub fn advance(s: &Shaped, tab: f64) -> f64 {
    px(Breaker { shaped: s, tab: fixed(tab), width: i32::MAX, wrap: TextWrap::None, blocks: false }.width(0..s.len()))
}

/// How many of `0..n` `before` holds for, when it does for the first ones only.
fn partition(n: u32, before: impl Fn(u32) -> bool) -> u32 {
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if before(mid) { lo = mid + 1 } else { hi = mid }
    }
    lo
}

impl TextLayout for Layout {
    fn size(&self) -> Size {
        self.size
    }
    fn natural_width(&self) -> f64 {
        self.natural
    }
    fn lines(&self) -> &[TextLine] {
        &self.lines
    }
    fn truncated(&self) -> bool {
        self.truncated
    }
    fn kept(&self) -> Option<usize> {
        self.cut.as_ref().map(|c| c.start + c.keep)
    }

    fn caret(&self, pos: usize, affinity: Affinity) -> Rect {
        let line = self.line_at(pos, affinity);
        Rect::new(self.x_of(line, pos, affinity), self.lines[line].rect.y, 0.0, self.rows[line].height)
    }

    /// Like Qt, above the text is its start and below it its end. Past the end of a line that wraps is the position
    /// before its last character, because the one after it is on the next line.
    fn hit(&self, p: Point) -> (usize, Affinity) {
        if p.y < 0.0 {
            return (0, Affinity::After);
        }
        if p.y >= self.size.h {
            return (self.shaped.text.len(), Affinity::After);
        }
        let line = self.lines.partition_point(|l| l.rect.bottom() <= p.y).min(self.lines.len() - 1);
        let (l, row) = (&self.lines[line], &self.rows[line]);
        let x = p.x - l.rect.x;
        let soft = self.lines.get(line + 1).is_some_and(|n| n.range.start == l.range.end);
        let past = if l.right_to_left { x <= 0.0 } else { x >= l.rect.w - px(row.tail) };
        if past && soft {
            return (self.byte(line, row.clusters.end - 1), Affinity::After);
        }
        if past {
            return (l.range.end, Affinity::After);
        }
        let mut at = l.range.start;
        for piece in self.pieces_of(line) {
            let rtl = piece.level & 1 != 0;
            self.clusters(line, piece, |c, x0, x1| {
                if px(x0) <= x && x < px(x1) {
                    let left = x <= px(x0 + x1) / 2.0;
                    at = self.byte(line, if left == rtl { c + 1 } else { c });
                }
            });
        }
        // The position can also be on the next line or across a change of direction.
        let seen = |a| (self.line_at(at, a), (self.x_of(self.line_at(at, a), at, a) - p.x).abs());
        let (after, before) = (seen(Affinity::After), seen(Affinity::Before));
        let other = after.0 != line || before.0 == line && before.1 < after.1;
        (at, if other { Affinity::Before } else { Affinity::After })
    }

    fn range_rects(&self, range: Range<usize>) -> Vec<Rect> {
        let mut out = Vec::new();
        for (i, l) in self.lines.iter().enumerate() {
            if l.range.end > range.start && l.range.start < range.end {
                self.boxes(i, |_, c| self.byte(i, c) < range.end && self.byte(i, c + 1) > range.start, &mut out);
            }
        }
        out
    }

    fn link_at(&self, p: Point) -> Option<Rc<str>> {
        self.span_at(p)?.link.clone()
    }

    fn objects(&self) -> Vec<(usize, Rect)> {
        let mut out = Vec::new();
        if self.shaped.spans.list.iter().all(|s| s.object.is_none()) {
            return out;
        }
        for (i, l) in self.lines.iter().enumerate() {
            let s = self.text_of(i);
            for p in self.pieces_of(i) {
                let run = &s.runs[p.run as usize];
                let Some((span, size)) = s.span(run).and_then(|s| Some((s, s.object?))) else { continue };
                // The line with an ellipsis has spans of its own.
                let at = self.byte(i, p.clusters.start);
                let Some(index) = self.shaped.spans.list.iter().position(|s| s.range.contains(&at)) else { continue };
                let y = l.baseline - f64::from(span.rise) - size.h;
                out.push((index, Rect::new(l.rect.x + px(p.x), y, size.w, size.h)));
            }
        }
        out.sort_by_key(|o| o.0);
        out
    }

    fn ink(&self) -> Rect {
        *self.ink.get_or_init(|| {
            let mut all = Union::default();
            self.each_glyph(|face, glyph, pen| {
                // Bold that the font lacks grows a letter to the sides and up.
                let bold = if face.bold { synthetic_bold::stroke(face.size) / 2.0 } else { 0.0 };
                let Some(r) = face.bounds(glyph) else { return };
                let r = [r[0] - bold, r[1] - 2.0 * bold, r[2] + bold, r[3]].map(f64::from);
                all.add([pen.x + r[0], pen.y + r[1], pen.x + r[2], pen.y + r[3]]);
            });
            all.rect()
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
