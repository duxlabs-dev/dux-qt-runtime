//! Text layout, as items ask for it. Positions in a string are UTF-8 byte offsets.

use std::any::Any;
use std::ops::Range;
use std::path::Path as FsPath;
use std::rc::Rc;

use crate::{Color, Path, Point, Rect, Size};

#[derive(Clone, Debug, PartialEq)]
pub struct FontSpec {
    /// In order of preference. Empty for the system's interface font.
    pub families: Vec<Rc<str>>,
    pub pixel_size: f32,
    /// CSS scale, `1..=1000`.
    pub weight: u16,
    pub italic: bool,
    /// Percent of the normal width.
    pub stretch: u16,
    pub underline: bool,
    pub overline: bool,
    pub strikeout: bool,
    /// Logical pixels added after each cluster.
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub caps: Caps,
    pub kerning: bool,
    /// OpenType features, such as `(*b"tnum", 1)`.
    pub features: Vec<([u8; 4], u32)>,
    /// Variable font axes, such as `(*b"FILL", 1.0)`. They win over `weight` and `stretch`.
    pub axes: Vec<([u8; 4], f32)>,
    pub hinting: Hinting,
    /// Lines are as high as the font's typographic metrics say, whichever it asks for itself.
    pub typographic_line: bool,
}

/// The size a font is drawn in that is given in points.
pub fn whole_pixels(size: f32) -> f32 {
    ((size * 100.0 + 0.5).floor() / 100.0).round().max(1.0)
}

impl Default for FontSpec {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            pixel_size: 13.0,
            weight: 400,
            italic: false,
            stretch: 100,
            underline: false,
            overline: false,
            strikeout: false,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            caps: Caps::Mixed,
            kerning: true,
            features: Vec::new(),
            axes: Vec::new(),
            hinting: Hinting::Default,
            typographic_line: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Caps {
    #[default]
    Mixed,
    AllUppercase,
    AllLowercase,
    SmallCaps,
    Capitalize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hinting {
    #[default]
    Default,
    None,
    Vertical,
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextWrap {
    #[default]
    None,
    Word,
    Anywhere,
    /// At words, and inside one that is wider than the line.
    WordOrAnywhere,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Elide {
    #[default]
    None,
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HAlign {
    /// Left, or right for text that reads right to left.
    #[default]
    Start,
    Left,
    Right,
    Center,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineHeight {
    /// Times the font's own line height.
    Proportional(f64),
    Fixed(f64),
    /// The font's own, and no less than this.
    Minimum(f64),
    /// Added to the font's own.
    Distance(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub range: Range<usize>,
    pub font: FontSpec,
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub link: Option<Rc<str>>,
    /// Shifts the baseline up, for super- and subscripts.
    pub rise: f32,
    /// An inline box, for an image, in place of the span's one character.
    pub object: Option<Size>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextRequest {
    pub text: Rc<str>,
    pub font: FontSpec,
    /// Ordered, without overlaps. What they leave out takes `font`.
    pub spans: Vec<TextSpan>,
    /// `None` lays lines out at their natural width.
    pub width: Option<f64>,
    /// Bounds the lines when eliding wrapped text.
    pub height: Option<f64>,
    pub wrap: TextWrap,
    pub elide: Elide,
    pub max_lines: Option<usize>,
    pub align: HAlign,
    pub line_height: LineHeight,
    /// How far the first line starts from the edge that text reads from.
    pub indent: f64,
    pub tab_stop: f64,
    /// Logical to device pixels, for rasterizing and [`crate::TextRender::Native`] snapping.
    pub scale: f64,
    /// Lines advance by whole pixels, as Qt's font metrics round them.
    pub integer_metrics: bool,
    /// Of an object, as if it were a font. In Qt's documents it's -1.
    pub object_leading: f64,
    /// A line height counts as in Qt's documents, where a line also moves within its height.
    pub document: bool,
    /// The space that fonts ask for between lines counts, and a line feed ends a paragraph with its spaces.
    /// In Qt they do in documents, but in a plain text a line feed only breaks the line.
    pub leading: bool,
}

impl TextRequest {
    pub fn new(text: impl Into<Rc<str>>, font: FontSpec) -> Self {
        Self {
            text: text.into(),
            font,
            spans: Vec::new(),
            width: None,
            height: None,
            wrap: TextWrap::None,
            elide: Elide::None,
            max_lines: None,
            align: HAlign::Start,
            line_height: LineHeight::Proportional(1.0),
            indent: 0.0,
            tab_stop: 80.0,
            scale: 1.0,
            integer_metrics: true,
            object_leading: 0.0,
            document: false,
            leading: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub range: Range<usize>,
    /// The line's box. `x` holds the alignment's shift.
    pub rect: Rect,
    /// From the top of the layout.
    pub baseline: f64,
    /// Of its fonts, whatever the line height makes of it.
    pub height: f64,
    pub right_to_left: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Affinity {
    /// Where two lines or directions meet, the side of the character before the position.
    Before,
    #[default]
    After,
}

pub trait TextLayout: std::fmt::Debug {
    /// The box of the lines, as `contentWidth` and `contentHeight`.
    fn size(&self) -> Size;
    /// The widest line without wrapping or eliding, as `implicitWidth`.
    fn natural_width(&self) -> f64;
    fn lines(&self) -> &[TextLine];
    /// Text was elided or lines were left out.
    fn truncated(&self) -> bool;
    /// The byte of the text where the ellipsis of an elided line stands.
    fn kept(&self) -> Option<usize> {
        None
    }
    /// The caret before the byte at `pos`: zero width.
    fn caret(&self, pos: usize, affinity: Affinity) -> Rect;
    fn hit(&self, p: Point) -> (usize, Affinity);
    fn range_rects(&self, range: Range<usize>) -> Vec<Rect>;
    fn link_at(&self, p: Point) -> Option<Rc<str>>;
    /// Boxes of the spans with an `object`, by span index.
    fn objects(&self) -> Vec<(usize, Rect)>;
    /// The box of the drawn glyphs, which can pass the lines' boxes.
    fn ink(&self) -> Rect;
    fn as_any(&self) -> &dyn Any;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontMetrics {
    pub ascent: f64,
    pub descent: f64,
    pub leading: f64,
    pub height: f64,
    pub line_spacing: f64,
    pub x_height: f64,
    pub cap_height: f64,
    pub average_char_width: f64,
    pub max_char_width: f64,
    pub min_left_bearing: f64,
    pub min_right_bearing: f64,
    pub underline_position: f64,
    pub overline_position: f64,
    pub strikeout_position: f64,
    pub line_width: f64,
}

/// The face a request really gets, as `Text.fontInfo` tells it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontInfo {
    pub family: String,
    pub style: String,
    pub weight: u16,
    pub bold: bool,
    pub italic: bool,
}

/// Describes a text, given what measures fonts.
pub type MakeRequest = dyn Fn(&dyn Fn(&FontSpec) -> FontMetrics) -> TextRequest;

pub trait TextEngine: Any {
    fn layout(&self, request: &TextRequest) -> Rc<dyn TextLayout>;
    /// The same for one of the many paragraphs of a long text, most of which are out of sight: an engine may keep only
    /// their measures, and lay them out again when they are asked for more. `how` has no text and no spans.
    fn paragraph(&self, text: Rc<str>, how: &Rc<TextRequest>) -> Rc<dyn TextLayout> {
        self.layout(&TextRequest { text, ..(**how).clone() })
    }
    /// The same for a paragraph with formats, which `make` describes whenever it is laid out.
    fn formatted(&self, make: Rc<MakeRequest>) -> Rc<dyn TextLayout> {
        self.layout(&make(&|font| self.metrics(font)))
    }
    fn metrics(&self, font: &FontSpec) -> FontMetrics;
    /// Width of one line, without a layout.
    fn advance(&self, text: &str, font: &FontSpec) -> f64;
    /// The glyphs' box around the baseline's origin, as `TextMetrics.tightBoundingRect`. Qt widens it on macOS:
    /// [`TextLayout::ink`] is exact everywhere.
    fn tight_bounds(&self, text: &str, font: &FontSpec) -> Rect;
    /// The box of `FontMetrics.boundingRect`, where the system's text library measures it, as CoreText does. Elsewhere
    /// it follows from the other measures.
    fn bounds(&self, _text: &str, _font: &FontSpec) -> Option<Rect> {
        None
    }
    fn outline(&self, text: &str, font: &FontSpec) -> Path;
    /// Registers a font file and gives the family names in it, the typographic one first.
    fn add_font_file(&self, path: &FsPath) -> Result<Vec<String>, String>;
    fn families(&self) -> Vec<String>;
    /// The family a request really gets.
    fn resolve_family(&self, font: &FontSpec) -> String;
    /// By default what was asked for, in the family it was found in, as Qt on Linux says.
    fn info(&self, font: &FontSpec) -> FontInfo {
        FontInfo {
            family: self.resolve_family(font),
            style: String::new(),
            weight: font.weight,
            bold: font.weight > 400,
            italic: font.italic,
        }
    }
    /// Rises whenever fonts are added, which outdates layouts.
    fn epoch(&self) -> u64;
}
