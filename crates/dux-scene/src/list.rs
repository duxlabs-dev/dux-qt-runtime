//! Display lists: one frame of a window, or one cached piece of it.
//!
//! A list is immutable once shared. Items keep their own `Rc<DisplayList>` and a frame refers to it with
//! [`Cmd::List`], so an item that didn't change costs a pointer copy, and a backend may cache what it derives from a
//! list by the list's address for as long as it holds the `Rc`.

use std::rc::Rc;
use std::sync::Arc;

use crate::{Affine, Buffer, Cap, Color, FillRule, Paint, Path, PathEl, Point, Rect, Size, Stroke, TextLayout};

#[derive(Clone, Debug, Default)]
pub struct DisplayList {
    pub cmds: Vec<Cmd>,
}

/// Most of them are lists in lists, so what has a payload of its own keeps it elsewhere: `Cmd::from` makes one of it.
#[derive(Clone, Debug)]
pub enum Cmd {
    /// Maps what follows, up to the matching [`Cmd::Restore`], through `transform` and multiplies its alpha by
    /// `opacity`. Opacity applies to each primitive, not to the group: overlapping children show through, as in Qt.
    Save {
        transform: Affine,
        opacity: f32,
    },
    Restore,
    /// Clips what follows, up to the matching [`Cmd::PopClip`]. Clips intersect.
    PushClip(Clip),
    PopClip,
    List(Rc<DisplayList>),
    /// `List` between its own `Save` and `Restore`, as each item has it in its parent's list.
    Child {
        transform: Affine,
        opacity: f32,
        list: Rc<DisplayList>,
    },
    /// As `List`, but an opacity around it fades the picture it makes, not each primitive. Costs a texture while it is
    /// below 1, and nothing otherwise.
    Group(Rc<DisplayList>),
    /// Opaque paint in local coordinates. Its owner keeps the payload immutable.
    Fragment {
        rect: Rect,
        data: Rc<dyn std::any::Any>,
    },
    Rect(Box<RectCmd>),
    /// Many boxes of one colour each, drawn one over the other as a [`RectCmd`] each with square corners, no border and
    /// soft edges would be.
    Boxes(Rc<Vec<(Rect, Color)>>),
    Shadow(Box<ShadowCmd>),
    Image(Box<ImageCmd>),
    Text(Box<TextCmd>),
    Path(Box<PathCmd>),
    Shader(Box<ShaderCmd>),
    /// Draws `list` into a texture ahead of the frame, for the commands that name `id`.
    Texture(Box<TextureDef>),
    Effect(Box<EffectCmd>),
}

macro_rules! boxed {
    ($($kind:ident($of:ty)),* $(,)?) => {$(
        impl From<$of> for Cmd {
            fn from(of: $of) -> Self {
                Self::$kind(Box::new(of))
            }
        }
    )*};
}

boxed! {
    Rect(RectCmd),
    Shadow(ShadowCmd),
    Image(ImageCmd),
    Text(TextCmd),
    Path(PathCmd),
    Shader(ShaderCmd),
    Texture(TextureDef),
    Effect(EffectCmd),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub rect: Rect,
    /// Top left, top right, bottom right, bottom left.
    pub radii: [f64; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct RectCmd {
    pub rect: Rect,
    pub radii: [f64; 4],
    /// `Linear` spans the rectangle for a `Rectangle.gradient`.
    pub fill: Paint,
    /// Drawn inside `rect`.
    pub border: f64,
    pub border_color: Color,
    pub antialias: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShadowCmd {
    pub rect: Rect,
    pub radii: [f64; 4],
    pub color: Color,
    pub offset: Point,
    /// Extent of the blur in logical pixels, as CSS `box-shadow`.
    pub blur: f64,
    pub spread: f64,
}

/// Decoded pixels. Premultiplied sRGB RGBA8, top row first, no padding.
#[derive(Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Buffer,
}

pub trait Snapshot: std::any::Any + Send + Sync {
    fn size(&self) -> (u32, u32);
    fn bytes(&self) -> usize;
    fn pixels(self: Arc<Self>) -> Option<Arc<Pixels>>;
    /// Has `read` look at the pixels where they are, for which a large one needs no copy. False where they can't be.
    fn look(&self, _read: &mut dyn FnMut(Lines<'_>)) -> bool {
        false
    }
}

/// Pixels as a GPU may leave them.
#[derive(Clone, Copy)]
pub struct Lines<'a> {
    pub bytes: &'a [u8],
    /// From one line to the next.
    pub stride: usize,
    /// Blue comes first instead of red.
    pub is_bgra: bool,
}

impl Snapshot for Pixels {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn bytes(&self) -> usize {
        self.rgba.len()
    }

    fn pixels(self: Arc<Self>) -> Option<Arc<Pixels>> {
        Some(self)
    }
}

/// A picture whose owner may let go of the pixels once they are uploaded.
pub trait Picture: std::fmt::Debug {
    fn size(&self) -> (u32, u32);
    /// Made again if they were let go, which takes as long as at first.
    fn pixels(&self) -> Option<Arc<Pixels>>;
    /// The renderer has had them for some paints, and keeps them until this is dropped if this returns true: they were
    /// let go.
    fn uploaded(&self) -> bool;
    fn snapshot(&self) -> Option<&dyn Snapshot> {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sampling {
    pub smooth: bool,
    pub mipmap: bool,
    pub wrap_x: Wrap,
    pub wrap_y: Wrap,
}

impl Default for Sampling {
    fn default() -> Self {
        Self { smooth: true, mipmap: false, wrap_x: Wrap::Clamp, wrap_y: Wrap::Clamp }
    }
}

#[derive(Clone, Debug)]
pub struct ImageCmd {
    pub source: TextureSource,
    /// In texels of the source. May run past its edges, where `sampling`'s wrap applies. Empty for all of a
    /// [`TextureSource::Texture`], whose size only the painter knows.
    pub src: Rect,
    pub dst: Rect,
    pub radii: [f64; 4],
    pub sampling: Sampling,
    pub tint: Color,
}

#[derive(Clone, Debug)]
pub enum TextureSource {
    Pixels(Rc<Pixels>),
    Picture(Rc<dyn Picture>),
    Texture(TextureId),
    /// A frame a [`crate::Platform`] owns: a screen capture or a video. It changes without a new list.
    External(u64),
}

impl TextureSource {
    /// In texels, of what is there without being drawn first.
    pub fn size(&self) -> Option<(u32, u32)> {
        match self {
            Self::Pixels(p) => Some((p.width, p.height)),
            Self::Picture(p) => Some(p.size()),
            Self::Texture(_) | Self::External(_) => None,
        }
    }

    pub fn read<T>(&self, with: impl FnOnce(&Pixels) -> T) -> Option<T> {
        match self {
            Self::Pixels(p) => Some(with(p)),
            Self::Picture(p) => p.pixels().map(|p| with(&p)),
            Self::Texture(_) | Self::External(_) => None,
        }
    }
}

/// Unique within the process while anything refers to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub u64);

#[derive(Clone, Debug)]
pub struct TextureDef {
    pub id: TextureId,
    pub list: Rc<DisplayList>,
    /// The part of `list`'s space the texture covers.
    pub source_rect: Rect,
    /// In device pixels. `None` for `source_rect` at the window's scale.
    pub size: Option<(u32, u32)>,
    pub mipmap: bool,
    pub samples: u8,
    /// Changes when the content does. A backend may keep the texture while it stays the same.
    pub revision: u64,
}

impl TextureDef {
    /// The revision of a texture that is defined just once. A backend may reuse it as soon as `list` is gone.
    pub const ONCE: u64 = 0;
    /// Set in the revision of a texture that stays as it was drawn, even if an [`TextureSource::External`] in it goes on.
    /// Without it that is drawn again, with the same revision. The rest of the number tells contents apart.
    pub const FROZEN: u64 = 1 << 63;
}

#[derive(Clone, Debug)]
pub struct TextCmd {
    pub layout: Rc<dyn TextLayout>,
    pub origin: Point,
    /// For the spans that name no colour of their own.
    pub color: Color,
    pub style: TextStyleEffect,
    pub render: TextRender,
    /// The selected byte range, with its text and background colours.
    pub selection: Option<(std::ops::Range<usize>, Color, Color)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextStyleEffect {
    #[default]
    Normal,
    Outline(Color),
    Raised(Color),
    Sunken(Color),
}

/// QML's `renderType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextRender {
    /// Subpixel positions, any transform.
    #[default]
    Qt,
    /// Glyph origins and baselines on whole device pixels.
    Native,
    Curve,
}

#[derive(Clone, Debug)]
pub struct PathCmd {
    pub path: Rc<Path>,
    pub fill: Option<(Paint, FillRule)>,
    pub stroke: Option<(Paint, Stroke)>,
    pub antialias: bool,
}

/// A straight line in one colour.
pub struct Line<'a> {
    pub from: Point,
    pub to: Point,
    pub color: Color,
    pub stroke: &'a Stroke,
}

impl Line<'_> {
    pub fn length(&self) -> f64 {
        (self.to.x - self.from.x).hypot(self.to.y - self.from.y)
    }

    /// From where it starts, with x along it, to where `m` has that. `None` where it has to be drawn as an outline:
    /// with round ends that don't stay circles or are too small to have an edge to speak of, or with corners that are
    /// far from square.
    pub fn axes(&self, m: Affine) -> Option<Affine> {
        let [a, b, c, d, ..] = m.0;
        let radius = if self.stroke.cap == Cap::Round { self.stroke.width / 2.0 } else { 0.0 };
        if radius > 0.0 && ((a, b) != (d, -c) && (a, b) != (-d, c) || radius * a.hypot(b) < 1.0) {
            return None;
        }
        let length = self.length();
        let (x, y) = ((self.to.x - self.from.x) / length, (self.to.y - self.from.y) / length);
        let m = m.then_inner(Affine([x, y, -y, x, self.from.x, self.from.y]));
        (m.inverse().is_some() && !m.is_skewed()).then_some(m)
    }
}

impl PathCmd {
    /// What its stroke comes to if that is a single line with soft edges, which can be drawn without a mask.
    pub fn line(&self) -> Option<Line<'_>> {
        let [PathEl::Move(from), PathEl::Line(to)] = self.path.0[..] else { return None };
        let Some((Paint::Solid(color), stroke)) = &self.stroke else { return None };
        (self.antialias && from != to && stroke.dash.is_empty()).then_some(Line { from, to, color: *color, stroke })
    }
}

/// A `ShaderEffect`: a fragment (and optionally vertex) shader over a rectangle.
#[derive(Clone, Debug)]
pub struct ShaderCmd {
    pub program: Rc<ShaderProgram>,
    pub rect: Rect,
    /// The uniform block, already laid out for the shader, except `qt_Matrix` and `qt_Opacity`.
    pub uniforms: Vec<u8>,
    /// By sampler, in the order of [`ShaderProgram::samplers`].
    pub textures: Vec<(TextureSource, Sampling)>,
    pub blend: bool,
    /// Subdivisions of the rectangle for a vertex shader that moves vertices.
    pub mesh: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct ShaderProgram {
    /// Unique per distinct program: a pipeline cache key.
    pub hash: u64,
    /// WGSL with an entry point `main`, binding the uniform block and samplers in group 0. `None` for Qt's default
    /// vertex shader.
    pub vertex: Option<String>,
    pub fragment: String,
    pub uniform_binding: u32,
    pub uniform_size: u32,
    pub matrix_offset: Option<u32>,
    pub opacity_offset: Option<u32>,
    pub samplers: Vec<SamplerBinding>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SamplerBinding {
    pub name: String,
    pub texture: u32,
    pub sampler: u32,
}

/// `MultiEffect` over a texture. Fields hold QML's values.
#[derive(Clone, Debug)]
pub struct EffectCmd {
    pub source: TextureSource,
    pub rect: Rect,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub colorization: f32,
    pub colorization_color: Color,
    /// Radius in logical pixels: `blur * blurMax`.
    pub blur: f64,
    /// Spreads the blur and the shadow's further.
    pub blur_multiplier: f64,
    /// Blurs as if the source's edge went on around it. Without, nothing is there.
    pub repeats_edge: bool,
    pub shadow: Option<EffectShadow>,
    pub mask: Option<EffectMask>,
}

impl EffectCmd {
    pub fn new(source: TextureSource, rect: Rect) -> Self {
        Self {
            source,
            rect,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            colorization: 0.0,
            colorization_color: Color::WHITE,
            blur: 0.0,
            blur_multiplier: 0.0,
            repeats_edge: false,
            shadow: None,
            mask: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct EffectShadow {
    pub color: Color,
    pub opacity: f32,
    pub blur: f64,
    pub offset: Point,
    pub scale: f64,
}

#[derive(Clone, Debug)]
pub struct EffectMask {
    pub source: TextureSource,
    pub inverted: bool,
    pub threshold: (f32, f32),
    pub spread: (f32, f32),
}

/// One frame of a window.
#[derive(Clone, Debug)]
pub struct Frame {
    pub list: Rc<DisplayList>,
    pub size: Size,
    pub clear: Color,
}

impl Frame {
    /// A window-sized solid backdrop over transparency is exactly a colour
    /// clear. Keep the cached item lists intact for grabs and other consumers.
    pub fn clear_backdrop(&mut self, scale: f64) {
        if self.clear.a != 0.0
            || self.size.is_empty()
            || (self.size.w * scale).fract() != 0.0
            || (self.size.h * scale).fract() != 0.0
        {
            return;
        }
        let window = Rect::new(0., 0., self.size.w, self.size.h);
        if let Some((color, list)) = backdrop(&self.list, window, 1.) {
            self.clear = color;
            self.list = list;
        }
    }
}

// Follow only the first draw. In particular, never cross a layer, a group
// with its own compositing or a clip smaller than the window.
fn backdrop(list: &DisplayList, window: Rect, mut alpha: f32) -> Option<(Color, Rc<DisplayList>)> {
    for (i, cmd) in list.cmds.iter().enumerate() {
        match cmd {
            Cmd::Save { transform, opacity } if *transform == Affine::IDENTITY => alpha *= opacity,
            Cmd::PushClip(c) if c.rect == window && c.radii == [0.; 4] => {}
            Cmd::List(child) => {
                let (color, child) = backdrop(child, window, alpha)?;
                let mut out = list.clone();
                out.cmds[i] = Cmd::List(child);
                return Some((color, Rc::new(out)));
            }
            Cmd::Child { transform, opacity, list: child } if *transform == Affine::IDENTITY => {
                let (color, child) = backdrop(child, window, alpha * opacity)?;
                let mut out = list.clone();
                out.cmds[i] = Cmd::Child { transform: *transform, opacity: *opacity, list: child };
                return Some((color, Rc::new(out)));
            }
            Cmd::Rect(r) if r.rect == window && r.border == 0. && r.radii == [0.; 4] && !r.antialias => {
                let Paint::Solid(color) = r.fill else { return None };
                let mut out = list.clone();
                out.cmds.remove(i);
                return Some((color.with_opacity(alpha), Rc::new(out)));
            }
            _ => return None,
        }
    }
    None
}

#[test]
fn a_command_is_small() {
    // Moving a list of children copies all of them.
    assert!(size_of::<Cmd>() <= 72, "{}", size_of::<Cmd>());
}
