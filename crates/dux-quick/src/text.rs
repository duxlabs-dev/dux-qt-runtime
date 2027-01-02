//! `Text`.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use dux_engine::{
    Error, Native, Obj, SigId, Slot, Value, class,
    link::resolve_url,
    valuetype::{base_font, pixels_per_point},
};
use dux_scene::{
    Affinity, Cmd, Color, DisplayList, Elide, FontSpec, HAlign, LineHeight, Point, Rect, Size, TextCmd, TextEngine,
    TextLayout, TextLine, TextRender, TextRequest, TextSpan, TextStyleEffect, TextWrap,
};

use crate::fonts::{self, elide};
use crate::item::{self, ITEM, Visual, item as i};
use crate::pictures::{self, Found, Ink, Picture, Pictures};
use crate::pointer::{Hover, Pointer};
use crate::rich::{self, Document, Part, Shape, Stand};
use crate::scene::{self, Input};
use crate::{host, image, styled};
use smallvec::{SmallVec, smallvec};

class! {
    pub TEXT "Text": ITEM, mod text {
        state: |_| Rc::new(TextState::default());
        filters: TextState;
        fixed: ["implicitWidth", "implicitHeight"];
        props {
            TEXT "text": Ty::String, flag::VIRTUAL;
            FONT "font": Ty::Font, flag::VIRTUAL;
            COLOR "color": Ty::Color;
            LINK_COLOR "linkColor": Ty::Color => Def::Color(0.0, 0.0, 1.0, 1.0);
            STYLE "style": Ty::Enum("TextStyle");
            STYLE_COLOR "styleColor": Ty::Color;
            H_ALIGN "horizontalAlignment": Ty::Enum("HAlignment"), flag::RESET => Def::Num(1.0);
            EFFECTIVE_H_ALIGN "effectiveHorizontalAlignment": Ty::Enum("HAlignment"), flag::READONLY => Def::Num(1.0);
            V_ALIGN "verticalAlignment": Ty::Enum("VAlignment") => Def::Num(32.0);
            WRAP "wrapMode": Ty::Enum("WrapMode");
            LINE_COUNT "lineCount": Ty::Int, flag::READONLY | flag::COMPUTED;
            TRUNCATED "truncated": Ty::Bool, flag::READONLY | flag::COMPUTED;
            MAX_LINES "maximumLineCount": Ty::Int, flag::RESET => Def::Num(2_147_483_647.0);
            FORMAT "textFormat": Ty::Enum("TextFormat") => Def::Num(2.0);
            ELIDE "elide": Ty::Enum("TextElideMode") => Def::Num(3.0);
            CONTENT_WIDTH "contentWidth": Ty::Real, flag::READONLY | flag::COMPUTED;
            CONTENT_HEIGHT "contentHeight": Ty::Real, flag::READONLY | flag::COMPUTED;
            PAINTED_WIDTH "paintedWidth": Ty::Real, flag::READONLY | flag::COMPUTED;
            PAINTED_HEIGHT "paintedHeight": Ty::Real, flag::READONLY | flag::COMPUTED;
            LINE_HEIGHT "lineHeight": Ty::Real => Def::Num(1.0);
            LINE_HEIGHT_MODE "lineHeightMode": Ty::Enum("LineHeightMode");
            BASE_URL "baseUrl": Ty::Url, flag::RESET;
            MIN_PIXEL_SIZE "minimumPixelSize": Ty::Int => Def::Num(12.0);
            MIN_POINT_SIZE "minimumPointSize": Ty::Int => Def::Num(12.0);
            FIT "fontSizeMode": Ty::Enum("FontSizeMode");
            RENDER_TYPE "renderType": Ty::Enum("RenderType");
            HOVERED_LINK "hoveredLink": Ty::String, flag::READONLY | flag::COMPUTED;
            QUALITY "renderTypeQuality": Ty::Int => Def::Num(-1.0);
            PADDING "padding": Ty::Real, flag::RESET;
            TOP_PADDING "topPadding": Ty::Real, flag::RESET;
            LEFT_PADDING "leftPadding": Ty::Real, flag::RESET | flag::VIRTUAL;
            RIGHT_PADDING "rightPadding": Ty::Real, flag::RESET;
            BOTTOM_PADDING "bottomPadding": Ty::Real, flag::RESET;
            FONT_INFO "fontInfo": Ty::Var, flag::READONLY | flag::COMPUTED;
            ADVANCE "advance": Ty::Size, flag::READONLY | flag::COMPUTED;
        }
        signals {
            LINK_ACTIVATED "linkActivated"("link");
            LINK_HOVERED "linkHovered"("link");
            LINE_LAID_OUT "lineLaidOut"("line");
            CONTENT_SIZE "contentSizeChanged";
        }
        notify {
            "elideModeChanged" => "elide";
        }
        methods {
            "forceLayout()" => |o, _| {
                refresh(o);
                Ok(Value::Undefined)
            };
            "doLayout" => |o, _| {
                refresh(o);
                Ok(Value::Undefined)
            };
            "linkAt(double,double)" => |o, a| match a {
                [x, y, ..] => Ok(link_at(o, Point::new(x.number(), y.number())).unwrap_or_default().into()),
                _ => Err(Error::new("Insufficient arguments")),
            };
        }
        enums {
            "HAlignment" { AlignLeft = 1, AlignRight = 2, AlignHCenter = 4, AlignJustify = 8 }
            "VAlignment" { AlignTop = 32, AlignBottom = 64, AlignVCenter = 128 }
            "TextStyle" { Normal = 0, Outline = 1, Raised = 2, Sunken = 3 }
            "TextFormat" { PlainText = 0, RichText = 1, AutoText = 2, MarkdownText = 3, StyledText = 4 }
            "TextElideMode" { ElideLeft = 0, ElideRight = 1, ElideMiddle = 2, ElideNone = 3 }
            "WrapMode" { NoWrap = 0, WordWrap = 1, WrapAnywhere = 3, WrapAtWordBoundaryOrAnywhere = 4, Wrap = 4 }
            "RenderType" { QtRendering = 0, NativeRendering = 1, CurveRendering = 2 }
            "RenderTypeQuality" {
                DefaultRenderTypeQuality = -1, LowRenderTypeQuality = 26, NormalRenderTypeQuality = 52,
                HighRenderTypeQuality = 104, VeryHighRenderTypeQuality = 208
            }
            "LineHeightMode" { ProportionalHeight = 0, FixedHeight = 1 }
            "FontSizeMode" { FixedSize = 0, HorizontalFit = 1, VerticalFit = 2, Fit = 3 }
        }
    }
}

class! {
    /// What `lineLaidOut` gives its handlers, to read and to move.
    TEXT_LINE "QQuickTextLine", mod text_line {
        kind: Kind::Abstract("");
        props {
            NUMBER "number": Ty::Int, flag::READONLY | flag::FINAL;
            WIDTH "width": Ty::Real, flag::FINAL;
            HEIGHT "height": Ty::Real, flag::FINAL;
            X "x": Ty::Real, flag::FINAL;
            Y "y": Ty::Real, flag::FINAL;
            IMPLICIT_WIDTH "implicitWidth": Ty::Real, flag::READONLY | flag::FINAL;
            IS_LAST "isLast": Ty::Bool, flag::READONLY | flag::FINAL;
        }
    }
}

const PADDINGS: [Slot; 4] = [text::TOP_PADDING, text::LEFT_PADDING, text::RIGHT_PADDING, text::BOTTOM_PADDING];

struct Shown {
    parts: SmallVec<[Part; 1]>,
    /// What only some texts have.
    around: Option<Box<Around>>,
    /// `contentWidth` and `contentHeight`.
    size: Size,
    implicit: Size,
    /// Whether that was worked out from a text.
    known: bool,
    lines: usize,
    /// The height of an empty last line, which `size` leaves out.
    tail: f64,
    /// What the line height adds below the last line, which doesn't count for the vertical alignment.
    below: f64,
    truncated: bool,
    /// Of the first line, from the top.
    baseline: f64,
    advance: Size,
    pixel_size: f32,
    right_to_left: bool,
    limits: Cell<Limits>,
    /// It has no room, and whether that was exactly none when the text came.
    no_room: Option<bool>,
}

impl Shown {
    /// Of the last line, to the end of its last character and not of the shape, which leans over that in italics.
    fn advance(&self) -> Size {
        // What is elided counts whole.
        if self.truncated && self.lines == 1 {
            return Size::new(self.implicit.w, self.advance.h);
        }
        let Some(l) = self.parts.last().map(|p| &p.layout) else { return self.advance };
        let Some(line) = l.lines().last().filter(|l| !l.right_to_left) else { return self.advance };
        let end = l.caret(line.range.end, Affinity::Before).x - line.rect.x;
        Size::new(if end > 0.0 { end.min(self.advance.w) } else { self.advance.w }, self.advance.h)
    }
}

struct Around {
    shapes: Vec<Shape>,
    pictures: Vec<Picture>,
}

impl Around {
    fn new(shapes: Vec<Shape>, pictures: Vec<Picture>) -> Option<Box<Self>> {
        (!shapes.is_empty() || !pictures.is_empty()).then(|| Box::new(Self { shapes, pictures }))
    }
}

/// The item's width and height, where they matter to its layout.
type Limits = (Option<f64>, Option<f64>);

/// The text without its markup.
struct Content {
    text: Rc<str>,
    spans: Vec<TextSpan>,
    images: Vec<Inline>,
}

/// A picture in styled text.
struct Inline {
    span: usize,
    stand: Stand,
    pixels: Option<Ink>,
}

/// What a text was read from: itself, its format and its `baseUrl`.
type Source = (Rc<str>, i32, String);

/// Rich text for a font and link colour, with its pictures as far as they came.
struct Read {
    key: (FontSpec, Color),
    doc: Rc<Document>,
    pictures: Vec<Option<Ink>>,
}

#[derive(Default)]
struct TextState {
    /// Which paddings don't follow `padding`.
    own: Cell<[bool; 4]>,
    /// `horizontalAlignment` was set, and doesn't follow the direction of the text.
    aligned: Cell<bool>,
    /// A slot is written from here, not by its owner.
    following: Cell<bool>,
    shown: RefCell<Option<Rc<Shown>>>,
    marked: OnceCell<Box<Marked>>,
    /// The implicit size was read, so that Qt works it out for texts without room too.
    asked: Cell<bool>,
    /// Without room it waits in the slots for that.
    waiting: Cell<bool>,
    /// Counts layouts: a handler of one may start the next.
    pass: Cell<u32>,
    /// The sizes of the last layout are on their way out.
    telling: Cell<bool>,
    /// It takes its implicit size, and what comes of that leaves its implicit width.
    taking: Cell<bool>,
    /// Which of [`MEASURED`] changed since they were told.
    untold: Cell<u8>,
}

/// What a text with markup has besides.
#[derive(Default)]
struct Marked {
    source: RefCell<Option<Source>>,
    read: RefCell<Option<Read>>,
    /// Between the paragraphs of Markdown, once there was any rich text.
    gap: Cell<Option<f64>>,
    pictures: Pictures,
    hovered: RefCell<Rc<str>>,
    /// The link the mouse button went down on.
    pressed: RefCell<Option<Rc<str>>>,
}

pub(crate) fn mirror_changed(o: &Obj) {
    if state(o).aligned.get() {
        let effective = crate::attached::alignment(o, o.stored_num(text::H_ALIGN));
        if effective != o.stored_num(text::EFFECTIVE_H_ALIGN) {
            o.set(text::EFFECTIVE_H_ALIGN, effective);
            refresh(o);
        }
    }
}

fn state(o: &Obj) -> &TextState {
    o.state().expect("only texts are asked for their text state")
}

fn marked(o: &Obj) -> &Marked {
    state(o).marked.get_or_init(Box::default)
}

/// The room the paddings leave of a width or height.
fn room(o: &Obj, across: bool) -> f64 {
    let (size, [a, b]) = if across {
        (i::WIDTH, [text::LEFT_PADDING, text::RIGHT_PADDING])
    } else {
        (i::HEIGHT, [text::TOP_PADDING, text::BOTTOM_PADDING])
    };
    (o.num(size) - o.num(a) - o.num(b)).max(0.0)
}

fn limits(o: &Obj) -> Limits {
    let bounded = o.num(text::ELIDE) as i32 != 3 || o.num(text::FIT) as i32 != 0;
    let height = (bounded && item::has_height(o)).then(|| o.num(i::HEIGHT));
    (item::has_width(o).then(|| o.num(i::WIDTH)), height)
}

fn h_align(o: &Obj) -> HAlign {
    if !state(o).aligned.get() {
        return HAlign::Start;
    }
    h_align_of(o.num(text::EFFECTIVE_H_ALIGN))
}

/// By `Qt.Alignment`.
pub(crate) fn h_align_of(n: f64) -> HAlign {
    match n as i32 {
        2 => HAlign::Right,
        4 => HAlign::Center,
        8 => HAlign::Justify,
        _ => HAlign::Left,
    }
}

fn wrap(o: &Obj) -> TextWrap {
    match o.num(text::WRAP) as i32 {
        1 => TextWrap::Word,
        3 => TextWrap::Anywhere,
        4 => TextWrap::WordOrAnywhere,
        _ => TextWrap::None,
    }
}

/// Whether the text isn't the one that was read last.
fn begin_source(o: &Obj) -> bool {
    let (s, new) =
        (marked(o), (o.string(text::TEXT), o.num(text::FORMAT) as i32, o.string(text::BASE_URL).to_string()));
    let is_new = s.source.borrow().as_ref() != Some(&new);
    if is_new {
        s.source.replace(Some(new));
        s.read.take();
        s.pictures.renew();
    }
    is_new
}

fn picture(o: &Obj, index: usize, source: &str, size: Size) -> Found {
    let base = image::resolve(o, &o.string(text::BASE_URL));
    let arrived = |o: &Obj| {
        marked(o).read.take();
        refresh(o);
    };
    marked(o).pictures.get(o, index, &resolve_url(&base, source), size, arrived)
}

fn content(o: &Obj, t: &dyn TextEngine, font: &FontSpec) -> Content {
    let given = o.string(text::TEXT);
    let markup = match o.num(text::FORMAT) as i32 {
        2 => styled::is_markup(&given),
        4 => true,
        _ => false,
    };
    if !markup {
        return Content { text: given, spans: Vec::new(), images: Vec::new() };
    }
    let link = o.get(text::LINK_COLOR).as_color().unwrap_or_default();
    let mut doc = styled::parse(&given, font, link);
    if begin_source(o) {
        doc.warnings.iter().for_each(|w| o.warn(w));
    }
    let mut images = Vec::with_capacity(doc.images.len());
    for (n, image) in doc.images.iter().enumerate() {
        let (pixels, natural) = match picture(o, n, &image.source, image.size.unwrap_or_default()) {
            Found::Ready { picture, natural } => (Some(Ink::Picture(picture)), Some(natural)),
            _ => (None, None),
        };
        let span = &mut doc.spans[image.span];
        // Its foot is where the letters' is.
        span.rise = -(t.metrics(&span.font).descent as f32);
        // A pixel is left free on each side. One that isn't there takes one away.
        let size = image.size.or(natural).map(|s| Size::new(s.w + 2.0, s.h));
        span.object = Some(size.unwrap_or(Size::new(-1.0, 0.0)));
        images.push(Inline { span: image.span, stand: image.stand, pixels });
    }
    Content { text: doc.text.into(), spans: doc.spans, images }
}

/// Where a layout has its pictures. It is `at` a place, and without the first spans of the text.
fn placed(l: &dyn TextLayout, images: &[Inline], at: Point, spans_before: usize) -> Vec<Picture> {
    if images.iter().all(|i| i.pixels.is_none()) {
        return Vec::new();
    }
    let found = l.objects().into_iter().filter_map(|(span, r)| {
        let image = images.iter().find(|i| i.span == span + spans_before)?;
        let line = l.lines().iter().map(|l| l.rect).find(|l| r.y + r.h / 2.0 < l.bottom()).unwrap_or(r);
        let down = match image.stand {
            Stand::Top => line.y,
            Stand::Middle => line.y + (line.h - r.h) / 2.0,
            Stand::Bottom => line.bottom() - r.h,
        };
        let rect = Rect::new(at.x + r.x + 1.0, at.y + down, r.w - 2.0, r.h);
        Some(Picture { rect, ink: image.pixels.clone()? })
    });
    found.collect()
}

fn line_height(o: &Obj) -> LineHeight {
    let height = o.num(text::LINE_HEIGHT);
    match o.num(text::LINE_HEIGHT_MODE) as i32 {
        1 => LineHeight::Fixed(height),
        _ => LineHeight::Proportional(height),
    }
}

/// How much higher than its fonts the line height makes a line, or how much less.
fn stretched(o: &Obj, line: Option<&TextLine>) -> f64 {
    let Some(natural) = line.map(|l| l.height.ceil()) else { return 0.0 };
    let more = match line_height(o) {
        LineHeight::Fixed(h) => h - natural,
        LineHeight::Proportional(k) => natural * (k - 1.0),
        _ => 0.0,
    };
    more.trunc()
}

fn request(o: &Obj, content: &Content, font: &FontSpec, width: Option<f64>) -> TextRequest {
    let mut r = TextRequest::new(content.text.clone(), font.clone());
    r.spans.clone_from(&content.spans);
    r.width = width;
    r.align = h_align(o);
    let lines = o.num(text::MAX_LINES);
    r.max_lines = (lines > 0.0 && lines < 2_147_483_647.0).then_some(lines as usize);
    r.line_height = line_height(o);
    // Without a width there is nothing to wrap or elide to.
    if width.is_some() {
        r.wrap = wrap(o);
        r.elide = elide(o.num(text::ELIDE));
    }
    r
}

/// Without the empty line after a last line break, which only the implicit height counts.
fn counted(l: &dyn TextLayout, text: &str) -> (usize, Size) {
    let (lines, size) = (l.lines(), l.size());
    match lines {
        [.., before, last] if text.ends_with('\n') && last.range.start == text.len() => {
            (lines.len() - 1, Size::new(size.w, before.rect.bottom()))
        }
        _ => (lines.len(), size),
    }
}

fn bottom(l: &dyn TextLayout) -> f64 {
    if l.lines().is_empty() { 0.0 } else { l.size().h }
}

/// The largest size from the smallest allowed up to the font's that fits, or the smallest.
fn fitted(o: &Obj, t: &dyn TextEngine, font: &FontSpec, width: Option<f64>, height: Option<f64>) -> f32 {
    let mode = o.num(text::FIT) as i32;
    let (across, down) = (width.filter(|_| mode & 1 != 0), height.filter(|_| mode & 2 != 0));
    if across.is_none() && down.is_none() {
        return font.pixel_size;
    }
    let by_points = o.num(text::MIN_POINT_SIZE) != 12.0 && o.num(text::MIN_PIXEL_SIZE) == 12.0;
    let least = if by_points {
        (o.num(text::MIN_POINT_SIZE) as f32 * pixels_per_point()).round()
    } else {
        o.num(text::MIN_PIXEL_SIZE) as f32
    };
    let fits = |size: f32| {
        let font = FontSpec { pixel_size: size, ..font.clone() };
        let mut r = request(o, &content(o, t, &font), &font, width);
        r.elide = Elide::None;
        let l = t.layout(&r);
        let one_line = down.is_some() || l.lines().iter().all(|n| n.range.end == r.text.len() || n.range.start == 0);
        across.is_none_or(|w| l.size().w <= w && (one_line || l.lines().len() == 1))
            && down.is_none_or(|h| l.size().h <= h)
    };
    let (mut low, mut high) = (least.max(1.0) as i32, font.pixel_size as i32);
    if low >= high || fits(font.pixel_size) {
        return font.pixel_size;
    }
    // `low` is taken to fit, `high` doesn't.
    while high - low > 1 {
        let mid = (low + high) / 2;
        if fits(mid as f32) { low = mid } else { high = mid }
    }
    low as f32
}

/// Why a text is laid out.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    Changed,
    Fonts,
    /// Only what it has room for.
    Resized,
    /// Someone wants its implicit size.
    Asked,
}

fn lay_out(o: &Obj, before: Option<&Shown>, why: Why) -> Option<Shown> {
    let t = host::text(o.engine())?;
    let full = fonts::shared(o, text::FONT);
    let wide = o.num(i::WIDTH);
    let width = (item::has_width(o) && wide > 0.0).then(|| room(o, true));
    let height = item::has_height(o).then(|| room(o, false));
    let pixel_size = fitted(o, &*t, &full, width, height);
    let font = if pixel_size == full.pixel_size {
        full.clone()
    } else {
        Rc::new(FontSpec { pixel_size, ..FontSpec::clone(&full) })
    };
    if matches!(o.num(text::FORMAT) as i32, 1 | 3) {
        // It alone keeps to no width at all. A negative one is none here too.
        let width = width.or((item::has_width(o) && wide == 0.0).then_some(0.0));
        return rich_text(o, &*t, &font, width);
    }
    let content = content(o, &*t, &font);
    let mut r = request(o, &content, &font, width);
    let eliding = item::has_width(o) && o.num(text::ELIDE) as i32 != 3;
    if eliding {
        r.height = height;
    }
    if o.is_listened(text::LINE_LAID_OUT) {
        return by_line(o, &*t, &r, &content.images);
    }
    let flat = r.elide == Elide::Right && height.is_some_and(|h| h <= 0.0);
    // An empty text only counts where its size is to be fitted, and once laid out it stays.
    let empty = r.text.is_empty();
    let no_room = eliding && (wide <= 0.0 || flat) && (!empty || o.num(text::FIT) != 0.0);
    if let Some(b) = before.filter(|b| no_room && empty && why == Why::Resized && b.lines > 0) {
        b.limits.set(limits(o));
        return None;
    }
    if let Some(b) = before.filter(|b| no_room && why == Why::Resized && b.no_room.is_some()) {
        b.limits.set(limits(o));
        return None;
    }
    // Qt lays such a text out for its implicit size only.
    let asked = state(o).asked.get() || before.is_some_and(|b| b.known);
    let nothing = no_room && (why == Why::Resized || !asked);
    if no_room && !nothing {
        (r.elide, r.height) = (Elide::None, None);
    }
    let mut l = t.layout(&r);
    let natural = l.natural_width();
    // One line in all is elided whether it may wrap or not.
    if eliding && r.wrap != TextWrap::None && wide > 0.0 && natural > wide && l.lines().len() == 1 && !l.truncated() {
        r.wrap = TextWrap::None;
        l = t.layout(&r);
    }
    let first = l.lines().first()?;
    let (right_to_left, baseline) = (first.right_to_left, first.baseline);
    let (lines, mut size) = if nothing { (0, Size::new(0.0, first.rect.h)) } else { counted(&*l, &r.text) };
    let mut implicit = Size::new(natural, bottom(&*l));
    let tail = if !nothing && r.text.ends_with('\n') && size.h > 0.0 { implicit.h - size.h } else { 0.0 };
    let none = before.and_then(|b| b.no_room).filter(|_| why != Why::Changed).unwrap_or(wide == 0.0);
    if no_room && why == Why::Asked && none {
        (size.w, implicit.w) = (0.0, 0.0);
    }
    if font.pixel_size != full.pixel_size {
        // As large as it would like to be.
        let mut r = request(o, &self::content(o, &*t, &full), &full, width);
        r.elide = Elide::None;
        let l = t.layout(&r);
        implicit = Size::new(l.natural_width(), bottom(&*l));
    } else if nothing {
        // It keeps what it had.
        implicit = before.map_or(Size::default(), |b| b.implicit);
    } else if r.height.is_some() && l.truncated() {
        r.height = None;
        implicit.h = bottom(&*t.layout(&r));
    }
    if let Some(b) = before.filter(|_| state(o).taking.get() && why == Why::Resized) {
        implicit.w = b.implicit.w;
    }
    let last = l.lines().last()?;
    Some(Shown {
        size,
        implicit,
        no_room: no_room.then_some(none),
        known: !r.text.is_empty() && (!nothing || asked),
        lines,
        tail,
        below: stretched(o, l.lines().get(lines.saturating_sub(1))),
        truncated: nothing || l.truncated(),
        baseline,
        advance: Size::new(last.rect.w, last.rect.y),
        pixel_size: font.pixel_size,
        right_to_left,
        limits: Cell::new(limits(o)),
        around: if nothing { None } else { Around::new(Vec::new(), placed(&*l, &content.images, Point::default(), 0)) },
        parts: if nothing { SmallVec::new() } else { smallvec![Part::new(Point::default(), l)] },
    })
}

fn read(o: &Obj, t: &dyn TextEngine, key: (FontSpec, Color)) -> Read {
    let given = o.string(text::TEXT);
    let mut doc = if o.num(text::FORMAT) == 1.0 {
        rich::html(&given, &key.0, key.1)
    } else {
        rich::markdown(&given, &key.0, key.1, marked(o).gap.get().unwrap_or_default())
    };
    let all = 0..doc.blocks.len();
    let pictures = pictures::place(&mut doc, t, all, |n, source, size| picture(o, n, source, size));
    Read { key, doc: Rc::new(doc), pictures }
}

/// Rich text and Markdown. They know no lines, and nothing elides them.
fn rich_text(o: &Obj, t: &dyn TextEngine, font: &FontSpec, width: Option<f64>) -> Option<Shown> {
    let s = marked(o);
    // Qt has no document before there is any text.
    if (begin_source(o) || s.gap.get().is_none()) && !o.string(text::TEXT).is_empty() {
        // Qt sets the font after the first text, and reads that with the application's.
        let points = match o.get(text::FONT) {
            Value::Font(f) if s.gap.get().is_some() => f.points,
            _ => base_font().points,
        };
        s.gap.set(Some(rich::paragraph_gap(points)));
    }
    let key = (font.clone(), o.get(text::LINK_COLOR).as_color()?);
    if s.read.borrow().as_ref().is_none_or(|r| r.key != key) {
        let read = read(o, t, key);
        s.read.replace(Some(read));
    }
    let read = s.read.borrow();
    let Read { doc, pictures, .. } = read.as_ref()?;
    let wrap = if width.is_some() { wrap(o) } else { TextWrap::None };
    let page = rich::place(
        doc,
        t,
        &rich::Setting { font, width, wrap, align: h_align(o), line_height: line_height(o), tab_stop: 80.0, far: None },
    );
    let last = page.parts.last().and_then(|p| p.layout.lines().last().cloned());
    let below = stretched(o, last.as_ref());
    Some(Shown {
        known: true,
        no_room: None,
        tail: 0.0,
        below,
        // With a width of its own, the implicit height leaves out what the line height adds to the last line.
        implicit: Size::new(page.natural_width, page.size.h - if item::has_width(o) { below } else { below.min(0.0) }),
        size: Size { w: page.size.w.max(width.unwrap_or(0.0)), h: page.size.h - below.min(0.0) },
        lines: 1,
        truncated: false,
        baseline: page.baseline,
        advance: Size::default(),
        pixel_size: font.pixel_size,
        right_to_left: page.right_to_left,
        limits: Cell::new(limits(o)),
        around: Around::new(page.shapes, pictures::placed(&page.pictures, pictures)),
        parts: page.parts.into(),
    })
}

/// Lays out line by line and lets the handlers of `lineLaidOut` move and narrow each.
fn by_line(o: &Obj, t: &dyn TextEngine, whole: &TextRequest, images: &[Inline]) -> Option<Shown> {
    let natural = t.layout(whole);
    let line = Obj::of(o.engine(), &TEXT_LINE);
    let max = whole.max_lines.unwrap_or(usize::MAX);
    let (mut parts, mut size): (SmallVec<[Part; 1]>, _) = (SmallVec::new(), Size::default());
    let (mut from, mut y, mut baseline, mut right_to_left) = (0, 0.0, 0.0, false);
    let (mut truncated, mut pictures) = (false, Vec::new());
    let advance = loop {
        let mut r = whole.clone();
        r.text = whole.text[from..].into();
        r.spans.retain(|s| s.range.end > from);
        for s in &mut r.spans {
            s.range = s.range.start.saturating_sub(from)..s.range.end - from;
        }
        let number = parts.len();
        // Only the last line allowed is elided.
        if number + 1 < max {
            r.elide = Elide::None;
        }
        (r.max_lines, r.height) = (Some(1), None);
        let mut l = t.layout(&r);
        let first = l.lines().first()?.clone();
        let after = |end: usize| {
            r.text[end..].chars().next().filter(|c| matches!(c, '\n' | '\u{2028}')).map_or(end, |c| end + c.len_utf8())
        };
        let is_last = number + 1 == max || after(first.range.end) >= r.text.len();
        let given = [r.width.unwrap_or(first.rect.w), first.rect.h, 0.0, y];
        for (slot, n) in SHAPE.into_iter().zip(given) {
            line.set_quiet(slot, n);
        }
        line.set_quiet(text_line::NUMBER, number);
        line.set_quiet(text_line::IMPLICIT_WIDTH, first.rect.w);
        line.set_quiet(text_line::IS_LAST, is_last);
        o.emit(text::LINE_LAID_OUT, &[line.clone().into()]);
        let [w, h, x, top] = SHAPE.map(|s| line.num(s));
        if w != given[0] {
            r.width = Some(w.max(0.0));
            l = t.layout(&r);
        }
        let now = l.lines().first()?.clone();
        if number == 0 {
            (baseline, right_to_left) = (top + now.baseline, now.right_to_left);
        }
        size = Size::new(size.w.max(x + now.rect.w), size.h.max(top + h));
        y = top + h;
        truncated |= l.truncated() && number + 1 == max;
        pictures.extend(placed(&*l, images, Point::new(x, top), whole.spans.len() - r.spans.len()));
        parts.push(Part::new(Point::new(x, top), l));
        let next = from + after(now.range.end);
        if next >= whole.text.len() || number + 1 == max || next == from {
            break Size::new(now.rect.w, top);
        }
        from = next;
    };
    Some(Shown {
        known: true,
        no_room: None,
        tail: 0.0,
        below: 0.0,
        size,
        implicit: Size::new(natural.natural_width(), size.h),
        lines: parts.len(),
        truncated,
        baseline,
        advance,
        pixel_size: whole.font.pixel_size,
        right_to_left,
        limits: Cell::new(limits(o)),
        parts,
        around: Around::new(Vec::new(), pictures),
    })
}

const SHAPE: [Slot; 4] = [text_line::WIDTH, text_line::HEIGHT, text_line::X, text_line::Y];

/// From the item's corner to the text's.
fn origin(o: &Obj, s: &Shown) -> Point {
    let free = if item::has_height(o) { room_signed(o) - s.size.h } else { s.tail - uncounted(o, s) };
    Point::new(o.num(text::LEFT_PADDING), o.num(text::TOP_PADDING) + aligned(o, free + s.below.max(0.0)))
}

/// How much of the room that is left over goes above the text.
fn aligned(o: &Obj, free: f64) -> f64 {
    match o.num(text::V_ALIGN) as i32 {
        64 => free,
        128 => free / 2.0,
        _ => 0.0,
    }
}

/// What the implicit height leaves out of an empty last line, until someone reads it.
fn uncounted(o: &Obj, s: &Shown) -> f64 {
    if state(o).asked.get() || !item::has_width(o) { 0.0 } else { s.tail }
}

/// The height between the paddings, below nothing when they pass each other.
fn room_signed(o: &Obj) -> f64 {
    o.num(i::HEIGHT) - o.num(text::TOP_PADDING) - o.num(text::BOTTOM_PADDING)
}

/// Lays the text out again and tells what changed of its sizes.
pub fn refresh(o: &Obj) {
    lay_out_again(o, Why::Changed);
}

/// Other fonts are there. The text is the one it was, with the room it had.
pub(crate) fn fonts_changed(o: &Obj) {
    lay_out_again(o, Why::Fonts);
}

fn lay_out_again(o: &Obj, why: Why) {
    if !o.is_complete() {
        return;
    }
    let s = state(o);
    if !s.asked.get()
        && [i::IMPLICIT_WIDTH, i::IMPLICIT_HEIGHT].iter().any(|n| o.is_read(*n) || o.is_listened(SigId::changed(*n)))
    {
        s.asked.set(true);
    }
    let pass = s.pass.get().wrapping_add(1);
    s.pass.set(pass);
    let before = s.shown.borrow().clone();
    let Some(shown) = lay_out(o, before.as_deref(), why) else { return };
    let shown = Rc::new(shown);
    if s.pass.get() != pass {
        return;
    }
    for (n, slot) in MEASURED.into_iter().enumerate() {
        if !measured(before.as_deref(), slot).same(&measured(Some(&shown), slot)) {
            let resized = matches!(slot, text::CONTENT_WIDTH | text::CONTENT_HEIGHT);
            s.untold.set(s.untold.get() | 1 << n | if resized { RESIZED } else { 0 });
        }
    }
    s.shown.replace(Some(shown.clone()));
    item::update(o);
    let current = || s.pass.get() == pass && !o.is_destroyed();
    if !s.aligned.get() {
        let side = if shown.right_to_left { 2.0 } else { 1.0 };
        s.following.set(true);
        o.set(text::H_ALIGN, side);
        s.following.set(false);
        o.set(text::EFFECTIVE_H_ALIGN, side);
    }
    let across = o.num(text::LEFT_PADDING) + o.num(text::RIGHT_PADDING);
    let down = o.num(text::TOP_PADDING) + o.num(text::BOTTOM_PADDING);
    let unknown = shown.lines == 0 && !shown.known;
    if s.waiting.replace(unknown) != unknown {
        if unknown {
            wait_for_reader(o)
        } else {
            o.make_part(i::IMPLICIT_WIDTH);
            o.make_part(i::IMPLICIT_HEIGHT);
        }
    }
    s.telling.set(true);
    if !unknown {
        let tail = uncounted(o, &shown);
        let outer = s.taking.replace(true);
        item::set_implicit_size(o, shown.implicit.w + across, shown.implicit.h + down - tail);
        s.taking.set(outer);
        if tail > 0.0 && current() {
            s.waiting.set(true);
            wait_for_reader(o)
        }
    }
    for (n, slot) in MEASURED.into_iter().enumerate() {
        // Between what is about lines and the sizes.
        if slot == text::CONTENT_WIDTH && current() {
            set_baseline(o, &shown);
            if current() && s.untold.get() & RESIZED != 0 {
                s.untold.set(s.untold.get() & !RESIZED);
                o.emit(text::CONTENT_SIZE, &[]);
            }
        }
        if current() && s.untold.get() & 1 << n != 0 {
            s.untold.set(s.untold.get() & !(1 << n));
            o.announce(slot);
        }
    }
    if current() {
        s.telling.set(false);
    }
    if current() && before.is_none_or(|b| b.pixel_size != shown.pixel_size) {
        o.announce(text::FONT_INFO);
    }
}

fn wait_for_reader(o: &Obj) {
    for slot in [i::IMPLICIT_WIDTH, i::IMPLICIT_HEIGHT] {
        let me = o.downgrade();
        o.delay(slot, move || ask(me.upgrade()));
    }
}

/// The implicit size of a text without room, or with an empty last line, is being read.
fn ask(o: Option<Obj>) {
    let Some(o) = o.filter(|o| state(o).waiting.get()) else { return };
    state(&o).asked.set(true);
    lay_out_again(&o, Why::Asked);
}

/// What is read from the layout, in the order it is told.
const MEASURED: [Slot; 7] = [
    text::LINE_COUNT,
    text::TRUNCATED,
    text::CONTENT_WIDTH,
    text::CONTENT_HEIGHT,
    text::PAINTED_WIDTH,
    text::PAINTED_HEIGHT,
    text::ADVANCE,
];
/// In what is untold: the signal for both content sizes, which comes before theirs.
const RESIZED: u8 = 1 << MEASURED.len();

fn measured(s: Option<&Shown>, slot: Slot) -> Value {
    match slot {
        text::LINE_COUNT => s.map_or(1, |s| s.lines).into(),
        text::TRUNCATED => s.is_some_and(|s| s.truncated).into(),
        text::CONTENT_WIDTH | text::PAINTED_WIDTH => s.map_or(0.0, |s| s.size.w).into(),
        text::CONTENT_HEIGHT | text::PAINTED_HEIGHT => s.map_or(0.0, |s| s.size.h).into(),
        text::ADVANCE => s.map_or(Size::new(-1.0, -1.0), |s| s.advance).into(),
        _ => Value::Undefined,
    }
}

fn set_baseline(o: &Obj, s: &Shown) {
    // Neither an empty last line that the implicit height counts nor a line height moves it.
    let down = if item::has_height(o) { aligned(o, room_signed(o) - s.size.h - s.below.min(0.0)) } else { 0.0 };
    o.set(i::BASELINE_OFFSET, o.num(text::TOP_PADDING) + down + s.baseline);
}

/// The text stays as it is and moves.
fn place(o: &Obj) {
    item::update(o);
    let shown = state(o).shown.borrow().clone();
    if let Some(s) = shown.filter(|_| !state(o).telling.get()) {
        set_baseline(o, &s);
    }
}

pub fn link_at(o: &Obj, p: Point) -> Option<Rc<str>> {
    let shown = state(o).shown.borrow().clone()?;
    let from = origin(o, &shown);
    let p = Point::new(p.x - from.x, p.y - from.y);
    shown.parts.iter().find_map(|part| part.layout.link_at(Point::new(p.x - part.at.x, p.y - part.at.y)))
}

/// Whether to follow the mouse, which keeps it from what is behind: only when someone wants to know.
fn follow_mouse(o: &Obj) {
    let handled = [text::LINK_ACTIVATED, text::LINK_HOVERED, SigId::changed(text::HOVERED_LINK)];
    scene::set_hovers(o, o.is_read(text::HOVERED_LINK) || handled.iter().any(|s| o.is_listened(*s)));
}

struct Links;

impl Input for Links {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        let link = link_at(o, e.at(o));
        let on = link.is_some();
        if on {
            marked(o).pressed.replace(link);
        }
        on
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        let from = state(o).marked.get().and_then(|m| m.pressed.take());
        if let Some(link) = from.filter(|l| link_at(o, e.at(o)).as_ref() == Some(l)) {
            o.emit(text::LINK_ACTIVATED, &[link.into()]);
        }
    }

    fn canceled(&self, o: &Obj) {
        if let Some(m) = state(o).marked.get() {
            m.pressed.take();
        }
    }

    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        let link = if how == Hover::Leave { None } else { link_at(o, e.at(o)) }.unwrap_or_default();
        if link.is_empty() && state(o).marked.get().is_none() {
            return;
        }
        if *marked(o).hovered.borrow() != link {
            marked(o).hovered.replace(link.clone());
            o.announce(text::HOVERED_LINK);
            o.emit(text::LINK_HOVERED, &[link.into()]);
        }
    }
}

impl TextState {
    fn follow(&self, o: &Obj, slot: Slot) {
        self.following.set(true);
        o.set(slot, o.num(text::PADDING));
        self.following.set(false);
    }
}

impl Native for TextState {
    fn ignores_declared(&self) -> bool {
        true
    }

    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw);
        scene::set_input(o, &Links);
        fonts::watch(o);
        if let Some(c) = o.ctx() {
            o.set_quiet(text::BASE_URL, Value::Url(c.doc().url().clone()));
        }
    }

    fn listened(&self, o: &Obj, signal: SigId, on: bool) {
        if signal == text::LINK_ACTIVATED {
            scene::set_buttons(o, u32::from(on));
        }
        follow_mouse(o);
    }

    dux_engine::filter_slots! {
        |self, o, slot, value| {
            text::LINE_HEIGHT if value.number() < 0.0 => { return None; }
            text::H_ALIGN if !self.following.get() => {
                if !self.aligned.replace(true) && value.number() == o.stored_num(slot) {
                    mirror_changed(o);
                }
            }
            text::TOP_PADDING | text::LEFT_PADDING | text::RIGHT_PADDING | text::BOTTOM_PADDING if !self.following.get() => {
                item::set_own(&self.own, PADDINGS.iter().position(|p| *p == slot).unwrap(), true);
            }
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        match slot {
            text::H_ALIGN => {
                self.aligned.set(false);
                refresh(o);
            }
            text::BASE_URL => {
                if let Some(c) = o.ctx() {
                    o.set(slot, Value::Url(c.doc().url().clone()));
                }
            }
            _ => {
                let Some(at) = PADDINGS.iter().position(|p| *p == slot) else { return false };
                item::set_own(&self.own, at, false);
                self.follow(o, slot);
            }
        }
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            text::TEXT
            | text::BASE_URL
            | text::FONT
            | text::LINK_COLOR
            | text::FORMAT
            | text::WRAP
            | text::MAX_LINES
            | text::LINE_HEIGHT
            | text::LINE_HEIGHT_MODE
            | text::FIT
            | text::MIN_PIXEL_SIZE
            | text::MIN_POINT_SIZE => refresh(o),
            text::ELIDE => lay_out_again(o, Why::Resized),
            text::PADDING => {
                for (p, own) in PADDINGS.iter().zip(self.own.get()) {
                    if !own {
                        self.follow(o, *p);
                    }
                }
            }
            text::TOP_PADDING..=text::BOTTOM_PADDING => refresh(o),
            text::H_ALIGN if !self.following.get() => {
                o.set(text::EFFECTIVE_H_ALIGN, crate::attached::alignment(o, o.stored_num(slot)));
                refresh(o);
            }
            text::V_ALIGN => place(o),
            text::COLOR | text::STYLE | text::STYLE_COLOR | text::RENDER_TYPE => item::update(o),
            i::WIDTH | i::HEIGHT => {
                let known = self.shown.borrow().as_ref().map(|s| s.limits.get());
                if known.is_some_and(|k| k != limits(o)) {
                    lay_out_again(o, Why::Resized);
                } else if slot == i::HEIGHT {
                    place(o);
                }
            }
            _ => {}
        }
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot == text::HOVERED_LINK {
            follow_mouse(o);
            return self.marked.get().map(|m| m.hovered.borrow().clone()).unwrap_or_default().into();
        }
        if slot != text::FONT_INFO {
            let shown = self.shown.borrow();
            if slot == text::ADVANCE
                && let Some(s) = shown.as_deref()
            {
                return s.advance().into();
            }
            return measured(shown.as_deref(), slot);
        }
        let font = fonts::font(o, text::FONT);
        let size = dux_scene::whole_pixels(self.shown.borrow().as_ref().map_or(font.pixel_size, |s| s.pixel_size));
        let info = host::text(o.engine()).map(|t| t.info(&font)).unwrap_or_default();
        o.engine().js().object(&[
            ("family", info.family.into()),
            ("styleName", info.style.into()),
            ("bold", info.bold.into()),
            ("weight", u32::from(info.weight).into()),
            ("italic", info.italic.into()),
            ("pointSize", f64::from(size / pixels_per_point()).into()),
            ("pixelSize", size.into()),
        ])
    }

    fn complete(&self, o: &Obj) {
        // A delegate can receive its visual parent after the initial stores.
        if self.aligned.get() {
            o.set(text::EFFECTIVE_H_ALIGN, crate::attached::alignment(o, o.stored_num(text::H_ALIGN)));
        }
        // A computed hoveredLink read during creation acquires its reader after the getter returns.
        follow_mouse(o);
        refresh(o);
    }

    fn destroyed(&self, _: &Obj) {
        self.shown.take();
    }
}

/// `renderType` by number.
pub(crate) fn render(n: f64) -> TextRender {
    match n as i32 {
        1 => TextRender::Native,
        2 => TextRender::Curve,
        _ => TextRender::Qt,
    }
}

struct Draw;

impl Visual for Draw {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let Some(s) = state(o).shown.borrow().clone() else { return };
        let color = |slot| o.get(slot).as_color().unwrap_or_default();
        let from = origin(o, &s);
        let style = match o.num(text::STYLE) as i32 {
            1 => TextStyleEffect::Outline(color(text::STYLE_COLOR)),
            2 => TextStyleEffect::Raised(color(text::STYLE_COLOR)),
            3 => TextStyleEffect::Sunken(color(text::STYLE_COLOR)),
            _ => TextStyleEffect::Normal,
        };
        let render = render(o.num(text::RENDER_TYPE));
        let ink = color(text::COLOR);
        if let Some(a) = &s.around {
            rich::paint(&a.shapes, from, ink, list);
            pictures::paint(&a.pictures, from, list);
        }
        for p in &s.parts {
            list.cmds.push(Cmd::from(TextCmd {
                layout: p.layout.clone(),
                origin: Point::new(from.x + p.at.x, from.y + p.at.y),
                color: ink,
                style,
                render,
                selection: None,
            }));
        }
    }
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register("QtQuick", &[], &[("Text", &TEXT)]);
}
