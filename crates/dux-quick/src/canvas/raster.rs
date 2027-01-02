//! Replay Canvas primitives for readback and composites that need destination pixels.
//! Keep geometry until paint, so a series of blends needs just one raster pass.
use super::*;
use ::image::{DynamicImage, ImageFormat, RgbaImage};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use dux_scene::Color;
use resvg::tiny_skia as sk;
use sk::{BlendMode::*, Mask, Pixmap, Transform};
use std::collections::HashSet;

/// Operations of earlier paints that are replayed. Beyond that they become one picture, or a drawing that is only ever
/// added to would cost more with each paint.
const OLD_OPS: usize = 1024;
/// Device pixels their masks and pictures may take: a few times the canvas's, as others in the window have some too, but
/// within these.
const OLD_TIMES: f64 = 4.;
const OLD_PIXELS: [f64; 2] = [1e6, 24e6];
/// The same of all operations. A frame's masks have to fit in one texture of the GPU, with those of the other items.
const OPS: usize = 1 << 16;
/// Boxes that are looked at together, as the bits of a number.
const NEAR: usize = 32;
/// How many looks at boxes cost as much as drawing one does.
const SAVED: usize = 256;
/// Boxes in one operation that still are few.
const FEW_BOXES: usize = 1 << 12;
const PIXELS: f64 = 32e6;
/// Device pixels of the textures that clips and blend modes may take together, and how many times the canvas that may be:
/// there can be many small ones. Qt has one picture of the whole canvas.
const TEXTURES: f64 = 32e6;
const TIMES: f64 = 24.;
const FEW: f64 = 2e6;
/// What even the smallest counts as, for the pass that draws it.
const LEAST: f64 = 16384.;
/// What a clip with its textures costs more than one drawn into a picture, in pixels of a canvas's picture, if it is small.
/// Each pixel of it takes some off.
const CLIP: f64 = 5000.;
const CLIP_PIXEL: f64 = 1.5;
/// Clips and blend modes, each of which reads what is in the one before.
const DEEP: usize = 32;
/// Looks at an operation for what a paint may take off, as thousands of rectangles have nothing in common.
const LOOKS: usize = 1 << 17;
/// The least any GPU takes, across and down.
const SIDE: f64 = 8192.;

#[derive(Clone, Copy)]
pub(super) struct Shadow {
    pub color: Color,
    pub offset: Point,
    pub blur: f64,
}
pub(super) struct Op {
    pub command: Cmd,
    pub transform: Affine,
    pub alpha: f32,
    pub clips: Rc<Vec<PathCmd>>,
    pub mode: BlendMode,
    pub shadow: Option<Shadow>,
    /// All it draws is in here, in the canvas's coordinates.
    pub reach: Rect,
    /// Of [`Context::turn`].
    pub turn: u32,
    /// Of [`Cmd::Boxes`], which has those that something covers stay as empty ones for a while, how many are, and what
    /// each [`NEAR`] of them reach.
    pub blank: usize,
    pub near: Vec<Rect>,
}
/// What is shown for some operations.
enum Built {
    List(Vec<Cmd>),
    /// They would take too many textures, or a picture of them takes less time.
    Large,
    Slow,
}
/// What some operations come to.
#[derive(Clone)]
pub(super) struct Raster {
    /// How many of them.
    upto: usize,
    scale: f64,
    pixels: Rc<Pixels>,
}
pub(super) fn blend(name: &str) -> Option<BlendMode> {
    Some(match name {
        "source-over" => SourceOver,
        "source-in" => SourceIn,
        "source-out" => SourceOut,
        "source-atop" => SourceAtop,
        "destination-over" => DestinationOver,
        "destination-in" => DestinationIn,
        "destination-out" => DestinationOut,
        "destination-atop" => DestinationAtop,
        "copy" => Source,
        "xor" => Xor,
        "lighter" => Plus,
        "qt-clear" => Clear,
        "qt-destination" => Destination,
        "qt-multiply" => Multiply,
        "qt-screen" => Screen,
        "qt-overlay" => Overlay,
        "qt-darken" => Darken,
        "qt-lighten" => Lighten,
        "qt-color-dodge" => ColorDodge,
        "qt-color-burn" => ColorBurn,
        "qt-hard-light" => HardLight,
        "qt-soft-light" => SoftLight,
        "qt-difference" => Difference,
        "qt-exclusion" => Exclusion,
        _ => return None,
    })
}
fn size(w: u32, h: u32) -> Result<sk::IntSize, Error> {
    sk::IntSize::from_wh(w, h)
        .filter(|_| u64::from(w) * u64::from(h) <= 64 << 20)
        .ok_or_else(|| Error::new("invalid canvas size"))
}
fn image_cmd(r: &Raster) -> Cmd {
    let (w, h) = (f64::from(r.pixels.width), f64::from(r.pixels.height));
    Cmd::from(ImageCmd {
        source: TextureSource::Pixels(r.pixels.clone()),
        src: Rect::new(0., 0., w, h),
        dst: Rect::new(0., 0., w / r.scale, h / r.scale),
        sampling: Default::default(),
        radii: [0.; 4],
        tint: Color::WHITE,
    })
}
/// The scale the canvas is seen at, or less where a picture of it would be too large.
fn density(o: &Obj, area: Rect) -> f64 {
    let s = image::scale(o).min(SIDE / area.w.max(area.h));
    if s.is_finite() && s > 0. { s } else { 1. }
}
/// Where nothing shows of what an opaque box covers.
struct Inner(Rect);
impl Inner {
    fn new(r: Rect, area: Rect) -> Self {
        // Soft edges leave something of the pixels they are on. What is beside the canvas is lost, as Qt has no place for it
        // either.
        let start = |r: f64, area: f64| if r <= area { -1e9 } else { r.ceil() };
        let end = |r: f64, area: f64| if r >= area { 1e9 } else { r.floor() };
        let (x, y) = (start(r.x, area.x), start(r.y, area.y));
        let (right, bottom) = (end(r.right(), area.right()), end(r.bottom(), area.bottom()));
        Self(Rect::new(x, y, right - x, bottom - y))
    }
    fn hides(&self, r: &Rect) -> bool {
        (r.x >= self.0.x) & (r.y >= self.0.y) & (r.right() <= self.0.right()) & (r.bottom() <= self.0.bottom())
    }
}
fn meet(a: &Rect, b: &Rect) -> bool {
    // All four at once, as it is asked for thousands.
    (a.x < b.right()) & (b.x < a.right()) & (a.y < b.bottom()) & (b.y < a.bottom())
}
fn stroke_reach(s: &Stroke) -> f64 {
    s.width / 2. * s.miter_limit.max(std::f64::consts::SQRT_2)
}
fn path_reach(p: &PathCmd) -> Rect {
    let r = p.path.control_box();
    r.inflate(p.stroke.as_ref().map_or(0., |(_, s)| stroke_reach(s)))
}
/// A curve is drawn as lines, which can pass the pixel it ends in, and the thinnest line is a pixel wide.
fn slack(p: &PathCmd) -> f64 {
    if p.stroke.is_none() && rectangular(&p.path).is_some() { 0. } else { 1. }
}
fn opaque(p: &Paint) -> bool {
    match p {
        Paint::Solid(c) => c.a >= 1.,
        Paint::Linear { stops, .. } | Paint::Conical { stops, .. } => stops.0.iter().all(|s| s.1.a >= 1.),
        // It may leave out what is beside its cone.
        Paint::Radial { .. } => false,
    }
}
pub(super) fn rectangular(p: &Path) -> Option<Rect> {
    let [PathEl::Move(a), PathEl::Line(b), PathEl::Line(c), PathEl::Line(d), rest @ ..] = &p.0[..] else { return None };
    let closed = rest.iter().all(|e| matches!(e, PathEl::Close) || matches!(e, PathEl::Line(p) if p == a));
    let upright = (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x)
        || (a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y);
    (closed && upright).then(|| Rect::new(a.x.min(c.x), a.y.min(c.y), (a.x - c.x).abs(), (a.y - c.y).abs()))
}
pub(super) fn same_clip(a: &PathCmd, b: &PathCmd) -> bool {
    a.path == b.path && a.fill == b.fill && a.stroke == b.stroke
}
fn same_clips(a: &Rc<Vec<PathCmd>>, b: &Rc<Vec<PathCmd>>) -> bool {
    Rc::ptr_eq(a, b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_clip(a, b))
}
/// A clip that needs no mask, as its edges are between device pixels.
fn on_pixels(clip: &PathCmd, scale: f64) -> Option<Rect> {
    let r = rectangular(&clip.path).filter(|_| clip.stroke.is_none())?;
    let whole = |v: f64| (v * scale - (v * scale).round()).abs() < 1e-6;
    [r.x, r.y, r.right(), r.bottom()].into_iter().all(whole).then_some(r)
}
/// The box around `reach` that starts and ends between pixels at `scale`, as what is drawn into a texture of any other
/// would come out blurred. In steps of some pixels, so that a clip that moves or grows finds textures of its size.
fn crop(reach: Rect, area: Rect, scale: f64) -> Rect {
    let whole = |n: &f64| (n * scale - (n * scale).round()).abs() < 1e-6;
    let Some(step) = (1..=8).map(f64::from).find(whole) else { return area };
    let r = reach.inflate(1.).intersect(area);
    if r.is_empty() {
        return Rect::default();
    }
    let step = step * (64. / (step * scale)).ceil();
    let (x, y) = ((r.x / step).floor() * step, (r.y / step).floor() * step);
    Rect::new(x, y, (r.right() / step).ceil() * step - x, (r.bottom() / step).ceil() * step - y)
}
impl Op {
    /// Without its clips and its shadow.
    fn shape(&self) -> Rect {
        let (r, slack) = match &self.command {
            Cmd::Rect(r) => (r.rect, 0.),
            Cmd::Boxes(all) => (all.iter().fold(Rect::default(), |r, b| r.union(b.0)), 0.),
            Cmd::Path(p) => (path_reach(p), slack(p)),
            Cmd::Image(i) => (i.dst, 0.),
            _ => Default::default(),
        };
        self.place(r).inflate(slack)
    }
    /// `None` for what is nowhere or without end, which Qt leaves out. A GPU may draw it over everything.
    pub fn measure(mut self) -> Option<Self> {
        let mut r = self.shape();
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
            return None;
        }
        if let Some(s) = &self.shadow {
            r = r.union(r.translate(s.offset.x, s.offset.y).inflate(spread(s.blur, 1.) as f64));
        }
        self.reach = self.clips.iter().fold(r, |r, c| r.intersect(path_reach(c).inflate(slack(c))));
        Some(self)
    }
    /// How many shapes it is.
    fn count(&self) -> usize {
        if let Cmd::Boxes(all) = &self.command { all.len() - self.blank } else { 1 }
    }
    /// Draws a box after what it draws, if it is a box as well, and like it in all but its colour.
    fn add_box(&mut self, r: Rect, color: Color, reach: Rect) -> bool {
        match &mut self.command {
            Cmd::Boxes(all) => {
                match self.near.last_mut().filter(|_| !all.len().is_multiple_of(NEAR)) {
                    Some(near) => *near = near.union(reach),
                    None => self.near.push(reach),
                }
                Rc::make_mut(all).push((r, color));
            }
            Cmd::Rect(first) if first.antialias && first.border == 0. && first.radii == [0.; 4] => {
                let Paint::Solid(c) = first.fill else { return false };
                self.near = vec![self.reach.union(reach)];
                self.command = Cmd::Boxes(Rc::new(vec![(first.rect, c), (r, color)]));
            }
            _ => return false,
        }
        self.reach = self.reach.union(reach);
        true
    }
    fn place(&self, r: Rect) -> Rect {
        if self.transform == Affine::IDENTITY { r } else { self.transform.map_rect(r) }
    }
    /// The numbers of its boxes for which `is` holds, all of which reach into `r`. Adds how many it looked at to `looks`.
    fn boxes_in(&self, r: Rect, looks: &mut usize, is: impl Fn(&Rect) -> bool) -> smallvec::SmallVec<[usize; 16]> {
        let mut found = smallvec::SmallVec::new();
        let Cmd::Boxes(all) = &self.command else { return found };
        let plain = self.transform == Affine::IDENTITY;
        *looks += self.near.len();
        for (n, (near, boxes)) in self.near.iter().zip(all.chunks(NEAR)).enumerate() {
            if meet(near, &r) {
                *looks += NEAR;
                // Without a branch for each, as they mostly aren't.
                let mut hits = 0_u32;
                for (i, (b, _)) in boxes.iter().enumerate() {
                    hits |= u32::from(if plain { is(b) } else { is(&self.transform.map_rect(*b)) }) << i;
                }
                while hits != 0 {
                    let i = hits.trailing_zeros() as usize;
                    hits &= hits - 1;
                    if !boxes[i].0.is_empty() {
                        found.push(n * NEAR + i);
                    }
                }
            }
        }
        found
    }
    /// Whether none of it is in `r`.
    fn misses(&self, r: Rect, looks: &mut usize) -> bool {
        match self.command {
            Cmd::Boxes(_) => self.boxes_in(r, looks, |b| meet(b, &r)).is_empty(),
            _ => !meet(&self.reach, &r),
        }
    }
    /// Lets go of its boxes that nothing in `inner` shows of. How many there were.
    fn drop_boxes(&mut self, inner: &Inner, looks: &mut usize) -> usize {
        let gone = self.boxes_in(inner.0, looks, |b| inner.hides(b));
        let (transform, blank) = (self.transform, self.blank + gone.len());
        let Cmd::Boxes(all) = &mut self.command else { return 0 };
        if gone.is_empty() {
            return 0;
        }
        let boxes = Rc::make_mut(all);
        gone.iter().for_each(|n| boxes[*n].0 = Rect::default());
        self.blank = blank;
        // Each of them costs something until then.
        if blank * 2 > boxes.len() {
            boxes.retain(|b| !b.0.is_empty());
            let reach =
                |all: &[(Rect, Color)]| all.iter().fold(Rect::default(), |r, b| r.union(transform.map_rect(b.0)));
            (self.blank, self.reach) = (0, reach(boxes));
            self.near = boxes.chunks(NEAR).map(reach).collect();
        }
        gone.len()
    }
    /// The box in which nothing shows of what was drawn before.
    pub fn covers(&self) -> Option<Rect> {
        if !self.clips.is_empty()
            || self.shadow.is_some()
            || self.alpha < 1.
            || !matches!(self.mode, SourceOver | Source | Clear)
            || !self.transform.is_axis_aligned()
        {
            return None;
        }
        let r = match &self.command {
            Cmd::Rect(r) if opaque(&r.fill) => r.rect,
            Cmd::Path(p) if p.stroke.is_none() && p.fill.as_ref().is_some_and(|f| opaque(&f.0)) => {
                rectangular(&p.path)?
            }
            _ => return None,
        };
        Some(self.transform.map_rect(r))
    }
    /// Only the GPU draws them.
    fn has_mipmaps(&self) -> bool {
        matches!(&self.command, Cmd::Image(i) if i.sampling.mipmap)
    }
    /// Device pixels of its mask or its picture. Those of an Image are shared and don't count.
    fn load(&self, area: Rect, scale: f64, seen: &mut HashSet<*const Pixels>) -> f64 {
        match &self.command {
            Cmd::Path(p) if self.is_plain_line(p, scale) => 0.,
            Cmd::Path(_) => {
                let r = self.reach.intersect(area);
                let w = (r.w * scale).max(1.);
                // Masks stand in rows.
                r.h * scale * SIDE / (SIDE / w).floor().max(1.)
            }
            Cmd::Image(i) => match &i.source {
                TextureSource::Pixels(p) if seen.insert(Rc::as_ptr(p)) => f64::from(p.width) * f64::from(p.height),
                _ => 0.,
            },
            _ => 0.,
        }
    }
    /// Whether the renderer needs no mask for it, wherever in the window the canvas is.
    fn is_plain_line(&self, p: &PathCmd, scale: f64) -> bool {
        let m = Affine::scale(scale, scale).then_inner(self.transform);
        let near = |r: Rect| r.x.min(r.y) > -SIDE && r.right().max(r.bottom()) < SIDE;
        p.line().is_some_and(|line| line.axes(m).is_some()) && near(m.map_rect(path_reach(p)))
    }
    fn push(&self, to: &mut Vec<Cmd>) {
        let save = self.transform != Affine::IDENTITY || self.alpha != 1.;
        if save {
            to.push(Cmd::Save { transform: self.transform, opacity: self.alpha });
        }
        to.push(self.command.clone());
        if save {
            to.push(Cmd::Restore);
        }
    }
    fn shader(&self, area: Rect) -> Option<&'static str> {
        let full = matches!(&self.command,Cmd::Rect(r) if self.transform.is_axis_aligned() && self.transform.map_rect(r.rect).intersect(area)==area)
            && self.clips.is_empty();
        Some(match self.mode {
            SourceIn if full => "source-in",
            SourceOut if full => "source-out",
            DestinationIn if full => "destination-in",
            DestinationAtop if full => "destination-atop",
            DestinationOut | Clear => "destination-out",
            SourceAtop => "source-atop",
            Xor => "xor",
            Plus => "lighter",
            _ => return None,
        })
    }
}
impl Context {
    /// The canvas's, which is asked for with every box.
    fn area(&self, canvas: &Obj) -> Rect {
        self.area.get().unwrap_or_else(|| {
            let area = area(canvas);
            self.area.set(Some(area));
            area
        })
    }
    /// Records a box in one colour, together with the one before if that is like it, as an operation of its own costs many
    /// times as much. `false` for one that isn't drawn as it is, or where the soft edges of a box would be wrong in its
    /// corners.
    pub(super) fn draw_box(&self, o: &Obj, canvas: &Obj, r: Rect, color: Color, clears: bool) -> bool {
        let look = self.look(o);
        let (mode, alpha) = if clears { (Clear, 1.) } else { (look.mode, look.alpha) };
        if !clears && (mode != SourceOver || look.shadow.is_some()) || !self.clips.borrow().is_empty() {
            return false;
        }
        let transform = self.matrix.get();
        if transform.is_skewed() {
            return false;
        }
        let reach = if transform == Affine::IDENTITY { r } else { transform.map_rect(r) };
        if ![reach.x, reach.y, reach.w, reach.h].iter().all(|v| v.is_finite()) {
            return false;
        }
        if !meet(&reach, &self.area(canvas)) {
            return true;
        }
        let covers = alpha >= 1. && color.a >= 1. && transform.is_axis_aligned();
        if covers && self.cover_box(reach, clears, canvas) {
            return true;
        }
        let mut ops = self.ops.borrow_mut();
        let n = ops.len();
        let fits = |op: &&mut Op| {
            op.turn == self.turn.get()
                && op.mode == mode
                && op.alpha == alpha
                && op.transform == transform
                && op.clips.is_empty()
                && op.shadow.is_none()
        };
        // A picture that has the last operation in it wouldn't have the box.
        let drawn = self.rasters.borrow().iter().any(|r| r.upto == n);
        let last = ops.last_mut().filter(fits).filter(|_| !drawn);
        let (count, few) = if let Some(op) = last
            && op.add_box(r, color, reach)
        {
            (op.count(), FEW_BOXES)
        } else {
            let (radii, fill, border_color) = ([0.; 4], Paint::Solid(color), Color::TRANSPARENT);
            let command = Cmd::from(RectCmd { rect: r, radii, fill, border: 0., border_color, antialias: true });
            let (clips, turn) = (self.clips.borrow().clone(), self.turn.get());
            ops.push(Op {
                command,
                transform,
                alpha,
                clips,
                mode,
                shadow: None,
                reach,
                turn,
                blank: 0,
                near: Vec::new(),
            });
            (n + 1, 16)
        };
        drop(ops);
        if count >= few && count.is_power_of_two() {
            self.painting(canvas);
        }
        true
    }
    pub(super) fn clear(&self) {
        self.ops.borrow_mut().clear();
        self.rasters.take();
        self.base.take();
        self.grows.set(false);
    }
    /// Lets go of what earlier paints drew under the opaque `op`. Whether it has nothing left to clear.
    pub(super) fn cover(&self, op: &Op, canvas: &Obj) -> bool {
        op.covers().is_some_and(|r| self.cover_box(r, op.mode == Clear, canvas))
    }
    /// The same for an opaque box, or one that clears.
    pub(super) fn cover_box(&self, r: Rect, clears: bool, canvas: &Obj) -> bool {
        let (area, turn) = (self.area(canvas), self.turn.get());
        if r.intersect(area) == area {
            self.clear();
            return clears;
        }
        if clears {
            self.grows.set(false);
        }
        let mut ops = self.ops.borrow_mut();
        if !clears && ops.first().is_none_or(|o| o.turn == turn) {
            return false;
        }
        // Once that is too many it isn't worth it for the rest of the paint.
        let mut looks = self.looks.get();
        if looks > LOOKS {
            return false;
        }
        let old = ops.partition_point(|o| o.turn != turn);
        looks += if clears { ops.len() } else { old };
        let inner = Inner::new(r, area);
        let gone: usize = ops[..old].iter_mut().map(|o| o.drop_boxes(&inner, &mut looks)).sum();
        // Each that goes needn't be drawn.
        looks = looks.saturating_sub(gone * SAVED);
        let mut gone = gone > 0;
        let hidden = |o: &Op| o.turn != turn && (o.count() == 0 || inner.hides(&o.reach));
        if ops[..old].iter().any(hidden) {
            gone = true;
            for r in self.rasters.borrow_mut().iter_mut() {
                r.upto -= ops[..r.upto].iter().filter(|o| hidden(o)).count();
            }
            // All after it move.
            looks += ops.len() * 4;
            ops.retain(|o| !hidden(o));
        }
        if !clears || !self.base.borrow().is_empty() {
            self.looks.set(looks);
            return false;
        }
        let around = r.inflate(1.);
        let nothing = ops.iter().all(|o| o.misses(around, &mut looks));
        self.looks.set(if nothing { looks.saturating_sub(SAVED) } else { looks });
        if nothing && gone {
            // What went is still in them.
            self.rasters.take();
        }
        nothing
    }
    /// A paint begins, or what was drawn is shown.
    pub(super) fn turn_over(&self) {
        self.turn.set(self.turn.get().wrapping_add(1));
        self.area.take();
        self.looks.set(0);
    }
    /// After a paint, as a hidden canvas paints too and nothing asks for its display list.
    pub(super) fn painted(&self, o: &Obj) {
        let old = self.ops.borrow().first().is_some_and(|op| op.turn != self.turn.get());
        if old || self.grows.get() {
            let area = area(o);
            self.settle(o, area, density(o, area), true);
        }
    }
    /// In the middle of a paint.
    pub(super) fn painting(&self, o: &Obj) {
        let area = area(o);
        self.settle(o, area, density(o, area), false);
    }
    /// Turns operations into a picture where there are too many, those of earlier paints only with `old`.
    fn settle(&self, o: &Obj, area: Rect, scale: f64, old: bool) {
        let is_old = |op: &Op| op.turn != self.turn.get() || self.grows.get();
        {
            // Most canvases clear themselves and draw a few shapes, which fit whatever they are.
            let ops = self.ops.borrow();
            let small = |op: &Op| !is_old(op) && op.count() < FEW_BOXES && !matches!(op.command, Cmd::Image(_));
            if ops.len() as f64 * area.h * scale * SIDE <= PIXELS && ops.iter().all(small) {
                return;
            }
        }
        let [least, limit] = OLD_PIXELS;
        let most = (area.w * area.h * scale * scale * OLD_TIMES).clamp(least, limit);
        let (mut seen, mut all, mut before) = (HashSet::new(), 0., 0.);
        let (mut shapes, mut old_shapes) = (0, 0);
        let ops = self.ops.borrow();
        for op in ops.iter() {
            all += op.load(area, scale, &mut seen);
            shapes += op.count();
            if is_old(op) {
                (before, old_shapes) = (all, shapes);
            }
        }
        let grows = old && old_shapes > OLD_OPS;
        if all <= PIXELS && shapes <= OPS && !grows && !(old && before > most) {
            return;
        }
        if old {
            self.grows.set(grows);
        }
        // Those of this paint too: in the next they would be in the way as well, and have been drawn twice by then.
        // But only the GPU has mipmaps.
        let is_smooth = |op: &Op| op.turn == self.turn.get() && op.has_mipmaps();
        let fits = all <= PIXELS && shapes <= OPS;
        let n = ops.iter().position(|op| fits && is_smooth(op)).unwrap_or(ops.len());
        drop(ops);
        if n == 0 {
            return;
        }
        // A canvas without a size stays as it is.
        _ = self.fold(o, n);
    }
    /// Has a picture take the place of the first `n` operations: one as it is seen, and one as scripts read it.
    fn fold(&self, o: &Obj, n: usize) -> Result<(), Error> {
        let mut base = vec![self.render(o, n, 1.)?];
        let scale = density(o, area(o));
        if scale != 1. {
            base.push(self.render(o, n, scale)?);
        }
        self.ops.borrow_mut().drain(..n);
        base.iter_mut().for_each(|r| r.upto = 0);
        self.rasters.replace(base.clone());
        self.base.replace(base);
        Ok(())
    }
    pub(super) fn display(&self, o: &Obj) -> Result<Vec<Cmd>, Error> {
        let area = area(o);
        let scale = density(o, area);
        self.settle(o, area, scale, true);
        let n = self.ops.borrow().len();
        let list = match self.build(o, area, scale)? {
            Built::List(list) => list,
            // What every paint draws anew is no use as a picture to draw over.
            Built::Large if self.ops.borrow().first().is_some_and(|op| op.turn != self.turn.get()) => {
                self.fold(o, n)?;
                vec![image_cmd(&self.render(o, 0, scale)?)]
            }
            // Another scale needs the operations again.
            Built::Large | Built::Slow => vec![image_cmd(&self.render(o, n, scale)?)],
        };
        self.turn_over();
        Ok(list)
    }
    fn build(&self, o: &Obj, area: Rect, scale: f64) -> Result<Built, Error> {
        // Texture composition covers the full canvas. Qt's painter only replaces
        // pixels under the shape, even in copy and source-in modes.
        let is_forced = |op: &Op| {
            op.shadow.is_some() || (!matches!(op.mode, SourceOver | DestinationOver) && op.shader(area).is_none())
        };
        let prefix = self.ops.borrow().iter().rposition(is_forced).map_or(0, |i| i + 1);
        let mut out = Vec::new();
        if prefix > 0 {
            out.push(image_cmd(&self.render(o, prefix, scale)?));
        } else if let Some(r) = self.below(scale) {
            out.push(image_cmd(&r));
        }
        let most = (area.w * area.h * scale * scale * TIMES).clamp(FEW, TEXTURES);
        let (mut texels, mut depth, mut lost) = (0., 0, 0.);
        let mut take = |r: Rect| texels += 2. * (r.w * r.h * scale * scale).max(LEAST);
        let ops = self.ops.borrow();
        let mut rest = ops[prefix..].iter().peekable();
        while let Some(op) = rest.next() {
            if op.mode == SourceOver && op.transform == Affine::IDENTITY && op.alpha == 1. && op.clips.is_empty() {
                out.push(op.command.clone());
                continue;
            }
            let mode = op.shader(area);
            let (mut src, mut reach, mut masks) = (Vec::new(), op.reach, 0);
            op.push(&mut src);
            // Those that follow with the same clip can share its textures. Where they overlap, each leaves something of
            // the one before at the soft edge of the clip.
            let shares = match op.mode {
                SourceOver => !op.clips.is_empty(),
                Clear | DestinationOut | SourceAtop => true,
                _ => false,
            };
            let joins = |next: &Op, reach: Rect| {
                shares
                    && next.mode == op.mode
                    && same_clips(&next.clips, &op.clips)
                    && (op.clips.is_empty() || next.reach.intersect(reach).is_empty())
            };
            while let Some(next) = rest.next_if(|next| joins(next, reach)) {
                next.push(&mut src);
                reach = reach.union(next.reach);
            }
            if !op.clips.is_empty() {
                let part = crop(reach, area, scale);
                if part.is_empty() {
                    continue;
                }
                for clip in op.clips.iter() {
                    if let Some(rect) = on_pixels(clip, scale) {
                        src.insert(0, Cmd::PushClip(Clip { rect, radii: [0.; 4] }));
                        src.push(Cmd::PopClip);
                        continue;
                    }
                    take(part);
                    let seen = reach.intersect(area);
                    lost += CLIP - CLIP_PIXEL * seen.w * seen.h * scale * scale;
                    masks += 1;
                    src = composite::compose(vec![Cmd::from(clip.clone())], src, "source-in", part)
                        .map_err(Error::new)?;
                }
            }
            depth += usize::from(mode.is_some());
            if let Some(mode) = mode {
                take(area);
                out = composite::compose(out, src, mode, area).map_err(Error::new)?;
            } else if op.mode == DestinationOver {
                src.append(&mut out);
                out = src;
            } else {
                out.extend(src);
            }
            if depth + masks > DEEP {
                return Ok(Built::Large);
            }
        }
        Ok(if texels > most {
            Built::Large
        } else if lost <= area.w * area.h * scale * scale || ops[prefix..].iter().any(Op::has_mipmaps) {
            Built::List(out)
        } else {
            Built::Slow
        })
    }
    /// What the operations are drawn over, as sharp as it is there.
    fn below(&self, scale: f64) -> Option<Raster> {
        let base = self.base.borrow();
        base.iter().find(|r| r.scale == scale).or(base.last()).cloned()
    }
    pub(super) fn pixels(&self, o: &Obj) -> Result<Rc<Pixels>, Error> {
        let n = self.ops.borrow().len();
        Ok(self.render(o, n, 1.)?.pixels)
    }
    /// The first `n` operations.
    fn render(&self, o: &Obj, n: usize, scale: f64) -> Result<Raster, Error> {
        let r = area(o);
        let side = |v: f64| (v * scale - 1e-9).ceil() as u32;
        let (width, height) = (side(r.w), side(r.h));
        let dims = size(width, height)?;
        let is_sized = |r: &Raster| r.scale == scale && r.pixels.width == width && r.pixels.height == height;
        let fits = |r: &Raster| is_sized(r) && r.upto <= n;
        let below = self.below(scale);
        // Those of a scale it was seen at before are of no use.
        let seen = density(o, r);
        let cached = {
            let mut rasters = self.rasters.borrow_mut();
            rasters.retain(|r| (r.scale == 1. || r.scale == seen) && (r.scale != scale || is_sized(r)));
            let last = (0..rasters.len()).filter(|i| fits(&rasters[*i])).max_by_key(|i| rasters[*i].upto);
            let cached = last.map(|i| rasters.remove(i));
            if cached.is_none() {
                // One of more operations stays next to it, for when those are drawn again.
                let most = rasters.iter().filter(|r| r.scale == scale).map(|r| r.upto).max();
                rasters.retain(|r| r.scale != scale || Some(r.upto) == most);
            }
            cached
        };
        let (start, mut dst) = match cached.or_else(|| below.clone().filter(fits)) {
            Some(r) if r.upto == n => {
                self.rasters.borrow_mut().push(r.clone());
                return Ok(r);
            }
            Some(Raster { upto, pixels, .. }) => {
                let data = Rc::try_unwrap(pixels).map(|p| p.rgba.into_vec()).unwrap_or_else(|p| p.rgba.to_vec());
                (upto, Pixmap::from_vec(data, dims).unwrap())
            }
            None => {
                let mut dst = Pixmap::new(width, height).unwrap();
                if let Some(r) = below {
                    draw(&image_cmd(&r), 1., &mut dst.as_mut(), Affine::scale(scale, scale), None, SourceOver);
                }
                (0, dst)
            }
        };
        let ops = self.ops.borrow();
        let mut stencil = Stencil::default();
        for part in ops[start..n].chunk_by(|a, b| same_clips(&a.clips, &b.clips)) {
            clipped(part, &mut dst, scale, &mut stencil);
        }
        let r = Raster { upto: n, scale, pixels: Rc::new(Pixels { width, height, rgba: dst.take().into() }) };
        self.rasters.borrow_mut().push(r.clone());
        Ok(r)
    }
}
/// Draws operations that have the same clips.
fn clipped(ops: &[Op], dst: &mut Pixmap, scale: f64, stencil: &mut Stencil) {
    let clips = &ops[0].clips;
    let (width, height) = (dst.width(), dst.height());
    if clips.is_empty() {
        ops.iter().for_each(|op| op.draw(&mut dst.as_mut(), Affine::default(), None, scale));
        return;
    }
    // A mask has the size of what is drawn to, which is why that is just the part where something shows.
    let reach = ops.iter().fold(Rect::default(), |r, op| r.union(op.reach));
    let reach = Affine::scale(scale, scale).map_rect(reach);
    let whole = |v: f64, most: u32| v.clamp(0., most.into()) as u32;
    let (x, y) = (whole(reach.x.floor(), width), whole(reach.y.floor(), height));
    let (w, h) = (whole(reach.right().ceil(), width) - x, whole(reach.bottom().ceil(), height) - y);
    if w == 0 || h == 0 {
        return;
    }
    let row = width as usize * 4;
    let rows = &mut dst.data_mut()[y as usize * row..(y + h) as usize * row];
    // Whole lines need no copy.
    if w * 2 >= width {
        let to = Affine::translate(0., -f64::from(y));
        let mask = Some(stencil.cut(clips, width, h, to, scale));
        let mut dst = sk::PixmapMut::from_bytes(rows, width, h).unwrap();
        ops.iter().for_each(|op| op.draw(&mut dst, to, mask, scale));
        return;
    }
    let to = Affine::translate(-f64::from(x), -f64::from(y));
    let mask = Some(stencil.cut(clips, w, h, to, scale));
    let mut own = Pixmap::new(w, h).unwrap();
    let (x, w) = (x as usize * 4, w as usize * 4);
    for (own, row) in own.data_mut().chunks_exact_mut(w).zip(rows.chunks_exact(row)) {
        own.copy_from_slice(&row[x..x + w]);
    }
    ops.iter().for_each(|op| op.draw(&mut own.as_mut(), to, mask, scale));
    for (own, row) in own.data().chunks_exact(w).zip(rows.chunks_exact_mut(row)) {
        row[x..x + w].copy_from_slice(own);
    }
}
/// The mask made last, as the cells of a table or a row of pictures each have one of the same shape.
#[derive(Default)]
struct Stencil {
    clips: Rc<Vec<PathCmd>>,
    /// Those of `clips`, in pixels of the mask.
    paths: Vec<Path>,
    mask: Option<Mask>,
}
impl Stencil {
    fn cut(&mut self, clips: &Rc<Vec<PathCmd>>, w: u32, h: u32, to: Affine, scale: f64) -> &Mask {
        let t = to.then_inner(Affine::scale(scale, scale));
        let mut paths: Vec<Path> = clips.iter().map(|c| (*c.path).clone()).collect();
        paths.iter_mut().for_each(|p| path::map(p, t));
        let known = self.mask.take().filter(|m| {
            let same = |(a, b): (&PathCmd, &PathCmd)| a.fill == b.fill && a.stroke == b.stroke;
            (m.width(), m.height(), clips.len()) == (w, h, self.clips.len())
                && self.clips.iter().zip(clips.iter()).all(same)
                && self.paths.iter().zip(&paths).all(|(a, b)| alike(a, b))
        });
        self.clips = clips.clone();
        let mask = known.unwrap_or_else(|| mask(clips, &paths, w, h, scale));
        self.paths = paths;
        self.mask.insert(mask)
    }
}
/// Equal but for what another place leaves of rounding.
fn alike(a: &Path, b: &Path) -> bool {
    let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6;
    a.0.len() == b.0.len()
        && a.0.iter().zip(&b.0).all(|pair| match pair {
            (PathEl::Move(a), PathEl::Move(b)) | (PathEl::Line(a), PathEl::Line(b)) => near(*a, *b),
            (PathEl::Quad(a, p), PathEl::Quad(b, q)) => near(*a, *b) && near(*p, *q),
            (PathEl::Cubic(a, c, p), PathEl::Cubic(b, d, q)) => near(*a, *b) && near(*c, *d) && near(*p, *q),
            (a, b) => matches!((a, b), (PathEl::Close, PathEl::Close)),
        })
}
/// `paths` are those of `clips` in pixels, and `scale` is what made them that.
fn mask(clips: &[PathCmd], paths: &[Path], w: u32, h: u32, scale: f64) -> Mask {
    let mut mask = Mask::new(w, h).unwrap();
    for (i, (clip, path)) in clips.iter().zip(paths).enumerate() {
        let path = shape(path).and_then(|path| match (&clip.stroke, &clip.fill) {
            (Some((_, stroke)), _) => {
                let stroke = Stroke { width: stroke.width * scale, ..stroke.clone() };
                Some((path.stroke(&pen(&stroke), 1.)?, sk::FillRule::Winding))
            }
            (None, fill) => Some((path, rule(fill.as_ref()?.1))),
        });
        let Some((path, rule)) = path.and_then(|(p, rule)| Some((near(p, Transform::identity())?, rule))) else {
            mask.clear();
            break;
        };
        if i == 0 {
            mask.fill_path(&path, rule, clip.antialias, Transform::identity());
        } else {
            mask.intersect_path(&path, rule, clip.antialias, Transform::identity());
        }
    }
    mask
}
/// Half of Qt's radius.
fn sigma(blur: f64, scale: f64) -> f32 {
    ((blur * scale) as f32 * 0.5).clamp(0.1, 256.)
}
/// Pixels the blur goes past a shape: three box filters go a little further than three times its sigma.
fn spread(blur: f64, scale: f64) -> i64 {
    if blur > 0. { (f64::from(sigma(blur, scale)) * 3.5).ceil() as i64 + 3 } else { 1 }
}
fn ink(c: Color) -> sk::Color {
    sk::Color::from_rgba(c.r, c.g, c.b, c.a).unwrap_or(sk::Color::TRANSPARENT)
}
fn point(p: Point) -> sk::Point {
    sk::Point::from_xy(p.x as f32, p.y as f32)
}
fn transform(a: Affine) -> Transform {
    let [a, b, c, d, e, f] = a.0.map(|v| v as f32);
    Transform::from_row(a, b, c, d, e, f)
}
fn shape(path: &Path) -> Option<sk::Path> {
    let mut b = sk::PathBuilder::new();
    for el in &path.0 {
        match *el {
            PathEl::Move(p) => b.move_to(p.x as f32, p.y as f32),
            PathEl::Line(p) => b.line_to(p.x as f32, p.y as f32),
            PathEl::Quad(a, p) => b.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::Cubic(a, c, p) => {
                b.cubic_to(a.x as f32, a.y as f32, c.x as f32, c.y as f32, p.x as f32, p.y as f32)
            }
            PathEl::Close => b.close(),
        }
    }
    b.finish()
}
/// Pixels from the origin. tiny-skia ends the process where the bounds of an outline pass 2^29.
const FAR: f32 = 1e8;
/// An outline to be filled. What of its lines is further away goes along that border, so that the rest stays in place. A
/// curve's points are moved in along their direction, which keeps most of what can be seen.
fn near(path: sk::Path, t: Transform) -> Option<sk::Path> {
    let is_near = |r: sk::Rect| [r.left(), r.top(), r.right(), r.bottom()].iter().all(|v| v.abs() <= FAR);
    if path.bounds().transform(t).is_some_and(is_near) {
        return Some(path);
    }
    let to = |mut p: sk::Point| {
        p.scale((FAR / p.x.abs().max(p.y.abs())).min(1.));
        p
    };
    fn line(b: &mut sk::PathBuilder, from: sk::Point, to: sk::Point) {
        if from == to {
            return;
        }
        let [x, y] = [[from.x, to.x], [from.y, to.y]].map(|v| v.map(f64::from));
        let far = f64::from(FAR);
        let crossing = |[a, b]: [f64; 2], at: f64| (at - a) / (b - a);
        let mut all = [crossing(x, -far), crossing(x, far), crossing(y, -far), crossing(y, far), 1.];
        all.sort_by(f64::total_cmp);
        for t in all.into_iter().filter(|t| *t > 0. && *t <= 1.) {
            let [x, y] = [x, y].map(|[a, b]| (a + (b - a) * t).clamp(-far, far) as f32);
            b.line_to(x, y)
        }
    }
    let mut b = sk::PathBuilder::new();
    let (mut start, mut last) = (sk::Point::zero(), sk::Point::zero());
    for s in path.transform(t)?.segments() {
        match s {
            sk::PathSegment::MoveTo(p) => {
                line(&mut b, last, start);
                b.move_to(p.x.clamp(-FAR, FAR), p.y.clamp(-FAR, FAR));
                (start, last) = (p, p)
            }
            sk::PathSegment::LineTo(p) => {
                line(&mut b, last, p);
                last = p
            }
            sk::PathSegment::QuadTo(a, p) => {
                b.quad_to(to(a).x, to(a).y, to(p).x, to(p).y);
                last = p
            }
            sk::PathSegment::CubicTo(a, c, p) => {
                b.cubic_to(to(a).x, to(a).y, to(c).x, to(c).y, to(p).x, to(p).y);
                last = p
            }
            sk::PathSegment::Close => {
                line(&mut b, last, start);
                b.close();
                last = start
            }
        }
    }
    line(&mut b, last, start);
    b.finish()?.transform(t.invert()?)
}
/// What a pen that is wider than a pixel draws, if it goes far.
fn far_outline(path: &sk::Path, s: &sk::Stroke, t: Transform) -> Option<sk::Path> {
    let scale = sk::PathStroker::compute_resolution_scale(&t);
    let by = s.width * s.miter_limit.max(2.);
    let r = path.bounds().outset(by, by).and_then(|r| r.transform(t));
    if s.width * scale <= 1. || r.is_some_and(|r| r.width().max(r.height()) < FAR) {
        return None;
    }
    let dashed = match &s.dash {
        // Too many dashes: tiny-skia then draws nothing.
        Some(d) => Some(path.dash(d, scale)?),
        None => None,
    };
    near(dashed.as_ref().unwrap_or(path).stroke(s, scale)?, t)
}
fn pen(s: &Stroke) -> sk::Stroke {
    let w = s.width as f32;
    sk::Stroke {
        width: w,
        miter_limit: s.miter_limit as f32,
        line_cap: match s.cap {
            Cap::Round => sk::LineCap::Round,
            Cap::Flat => sk::LineCap::Butt,
            Cap::Square => sk::LineCap::Square,
        },
        line_join: match s.join {
            Join::Round => sk::LineJoin::Round,
            Join::Bevel => sk::LineJoin::Bevel,
            Join::Miter => sk::LineJoin::Miter,
        },
        dash: sk::StrokeDash::new(s.dash.iter().map(|x| *x as f32 * w).collect(), s.dash_offset as f32 * w),
    }
}
fn rule(r: FillRule) -> sk::FillRule {
    if r == FillRule::OddEven { sk::FillRule::EvenOdd } else { sk::FillRule::Winding }
}
fn upright(r: Rect) -> Option<sk::Rect> {
    sk::Rect::from_xywh(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}
fn rect_path(r: Rect) -> Option<sk::Path> {
    Some(sk::PathBuilder::from_rect(upright(r)?))
}
fn brush(p: &Paint) -> Option<sk::Shader<'static>> {
    let stops = |s: &Stops| s.0.iter().map(|(x, c)| sk::GradientStop::new(*x, ink(*c))).collect();
    let t = Transform::identity();
    let pad = sk::SpreadMode::Pad;
    match p {
        Paint::Solid(c) => Some(sk::Shader::SolidColor(ink(*c))),
        Paint::Linear { from, to, stops: s, .. } => sk::LinearGradient::new(point(*from), point(*to), stops(s), pad, t),
        Paint::Radial { center, radius, focal, focal_radius, stops: s, .. } => sk::RadialGradient::new(
            point(*focal),
            *focal_radius as f32,
            point(*center),
            *radius as f32,
            stops(s),
            pad,
            t,
        ),
        Paint::Conical { center, angle, stops: s } => {
            let m = Affine::translate(center.x, center.y)
                .then_inner(Affine::rotate(-angle))
                .then_inner(Affine::scale(1., -1.));
            sk::SweepGradient::new(point(Point::default()), 0., 360., stops(s), pad, transform(m))
        }
    }
}
impl Op {
    /// `to` moves the canvas in `dst`, in device pixels.
    fn draw(&self, dst: &mut sk::PixmapMut, to: Affine, mask: Option<&Mask>, scale: f64) {
        let place = to.then_inner(Affine::scale(scale, scale));
        if let Some(shadow) = &self.shadow {
            self.cast(shadow, dst, mask, place, scale);
        }
        draw(&self.command, self.alpha, dst, place.then_inner(self.transform), mask, self.mode);
    }
    /// Draws the shadow of all of the shape, also of what is beside the canvas. Costs what the shape does, not the canvas.
    fn cast(&self, s: &Shadow, dst: &mut sk::PixmapMut, mask: Option<&Mask>, place: Affine, scale: f64) {
        let shape = place.map_rect(self.shape());
        let (dx, dy) = ((s.offset.x * scale).round(), (s.offset.y * scale).round());
        let by = spread(s.blur, scale) as f64;
        let seen = Rect::new(-dx, -dy, dst.width().into(), dst.height().into());
        // Blurred, what is this far beside it still shows.
        let r = shape.inflate(by).intersect(seen.inflate(by));
        let (x, y) = (r.x.floor(), r.y.floor());
        let (w, h) = ((r.right().ceil() - x) as u32, (r.bottom().ceil() - y) as u32);
        if r.is_empty() || size(w, h).is_err() {
            return;
        }
        let mut src = Pixmap::new(w, h).unwrap();
        let place = Affine::translate(-x, -y).then_inner(place).then_inner(self.transform);
        draw(&self.command, self.alpha, &mut src.as_mut(), place, None, SourceOver);
        let alpha = src.pixels().iter().map(|p| p.alpha()).collect();
        let mut alpha = ::image::GrayImage::from_raw(w, h, alpha).unwrap();
        if s.blur > 0. {
            alpha = ::image::imageops::fast_blur(&alpha, sigma(s.blur, scale));
        }
        for (p, a) in src.pixels_mut().iter_mut().zip(alpha.into_raw()) {
            *p = ink(s.color.with_opacity(f32::from(a) / 255.)).premultiply().to_color_u8();
        }
        dst.draw_pixmap(
            (x + dx) as i32,
            (y + dy) as i32,
            src.as_ref(),
            &sk::PixmapPaint { blend_mode: self.mode, ..Default::default() },
            Transform::identity(),
            mask,
        );
    }
}
/// What has to be drawn for a shape to clear all that is under it, whatever its colour.
pub(super) fn clearing(command: Cmd) -> Cmd {
    let white = Paint::Solid(Color::WHITE);
    match command {
        Cmd::Path(mut p) => {
            p.fill.iter_mut().for_each(|f| f.0 = white.clone());
            p.stroke.iter_mut().for_each(|s| s.0 = white.clone());
            Cmd::Path(p)
        }
        Cmd::Image(i) => {
            let border_color = Color::TRANSPARENT;
            Cmd::from(RectCmd { rect: i.dst, radii: [0.; 4], fill: white, border: 0., border_color, antialias: false })
        }
        Cmd::Rect(mut r) => {
            r.fill = white;
            Cmd::Rect(r)
        }
        other => other,
    }
}
/// Draws an opaque box on whole pixels, or clears them, which is all that many boxes need. `false` for any other.
fn fill_plainly(r: Rect, c: Color, alpha: f32, dst: &mut sk::PixmapMut, mode: BlendMode) -> bool {
    let sides = [r.x, r.y, r.right(), r.bottom()];
    if c.a * alpha < 1. || !matches!(mode, SourceOver | DestinationOut) || sides.iter().any(|v| v.fract() != 0.) {
        return false;
    }
    let c = if mode == DestinationOut { Color::TRANSPARENT } else { c };
    let (c, width) = (ink(c).premultiply().to_color_u8(), dst.width() as usize);
    let (w, h) = (f64::from(dst.width()), f64::from(dst.height()));
    let [x0, y0, x1, y1] = [sides[0].clamp(0., w), sides[1].clamp(0., h), sides[2].clamp(0., w), sides[3].clamp(0., h)];
    let rows = dst.pixels_mut().chunks_exact_mut(width);
    for row in rows.skip(y0 as usize).take((y1 - y0) as usize) {
        row[x0 as usize..x1 as usize].fill(c);
    }
    true
}
fn draw(command: &Cmd, alpha: f32, dst: &mut sk::PixmapMut, place: Affine, mask: Option<&Mask>, mode: BlendMode) {
    let t = transform(place);
    // tiny-skia's own also clears beside a mask. So do its Source, SourceIn, SourceOut, DestinationIn and
    // DestinationAtop, which nothing stands in for yet.
    let mode = if mode == Clear { DestinationOut } else { mode };
    fn paint(mut shader: sk::Shader, aa: bool, mode: BlendMode, alpha: f32) -> sk::Paint {
        shader.apply_opacity((alpha * 255.).floor() / 255.);
        sk::Paint { shader, anti_alias: aa, blend_mode: mode, ..Default::default() }
    }
    match command {
        Cmd::Boxes(all) => {
            let (fill, border_color) = (Paint::Solid(Color::WHITE), Color::TRANSPARENT);
            let rect = Rect::default();
            let mut one = RectCmd { rect, radii: [0.; 4], fill, border: 0., border_color, antialias: true };
            for (rect, color) in all.iter().filter(|b| !b.0.is_empty()) {
                if place.is_axis_aligned()
                    && mask.is_none()
                    && fill_plainly(place.map_rect(*rect), *color, alpha, dst, mode)
                {
                    continue;
                }
                (one.rect, one.fill) = (*rect, Paint::Solid(*color));
                draw(&Cmd::from(one.clone()), alpha, dst, place, mask, mode);
            }
        }
        Cmd::Rect(r) => {
            // tiny-skia has a much shorter way for upright rectangles, but not under a transform.
            if let Paint::Solid(c) = &r.fill
                && place.is_axis_aligned()
            {
                // Nothing has to be read where nothing stays.
                let (c, mode) = if mode == DestinationOut && mask.is_none() && c.a * alpha >= 1. {
                    (Color::TRANSPARENT, Source)
                } else {
                    (*c, mode)
                };
                if let Some(rect) = upright(place.map_rect(r.rect)) {
                    let brush = sk::Shader::SolidColor(ink(c));
                    dst.fill_rect(rect, &paint(brush, r.antialias, mode, alpha), Transform::identity(), mask);
                }
            } else if let (Some(p), Some(b)) = (rect_path(r.rect).and_then(|p| near(p, t)), brush(&r.fill)) {
                dst.fill_path(&p, &paint(b, r.antialias, mode, alpha), sk::FillRule::Winding, t, mask);
            }
        }
        Cmd::Path(c) => {
            let Some(p) = shape(&c.path) else { return };
            if let Some((f, r)) = &c.fill
                && let Some(b) = brush(f)
                && let Some(p) = near(p.clone(), t)
            {
                dst.fill_path(&p, &paint(b, c.antialias, mode, alpha), rule(*r), t, mask);
            }
            if let Some((f, s)) = &c.stroke
                && let Some(b) = brush(f)
            {
                let (stroke, paint) = (pen(s), paint(b, c.antialias, mode, alpha));
                match far_outline(&p, &stroke, t) {
                    Some(p) => dst.fill_path(&p, &paint, sk::FillRule::Winding, t, mask),
                    None => dst.stroke_path(&p, &paint, &stroke, t, mask),
                }
            }
        }
        Cmd::Image(i) => {
            _ = i.source.read(|p| {
                let Some(src) = sk::PixmapRef::from_bytes(&p.rgba, p.width, p.height) else { return };
                let Some(path) = rect_path(i.dst).and_then(|p| near(p, t)) else { return };
                let wrap = if i.sampling.wrap_x == Wrap::Repeat || i.sampling.wrap_y == Wrap::Repeat {
                    sk::SpreadMode::Repeat
                } else {
                    sk::SpreadMode::Pad
                };
                let quality = if i.sampling.smooth { sk::FilterQuality::Bilinear } else { sk::FilterQuality::Nearest };
                let m = Affine::translate(i.dst.x, i.dst.y)
                    .then_inner(Affine::scale(i.dst.w / i.src.w, i.dst.h / i.src.h))
                    .then_inner(Affine::translate(-i.src.x, -i.src.y));
                let shader = sk::Pattern::new(src, wrap, quality, 1., transform(m));
                dst.fill_path(&path, &paint(shader, false, mode, alpha), sk::FillRule::Winding, t, mask);
            })
        }
        _ => unreachable!("Canvas only emits rectangles, paths and images"),
    }
}
fn data(o: &Obj, width: u32, height: u32, rgba: &[u8]) -> Value {
    let js = o.engine().js();
    let bytes = js.with(|c| {
        let v = c.new_bytes(rgba);
        js.from_js(c, v)
    });
    js.object(&[("width", (width as f64).into()), ("height", (height as f64).into()), ("data", bytes)])
}
pub(super) fn image_data(o: &Obj, v: &Value) -> Option<Pixels> {
    let Value::Js(r) = v else { return None };
    let js = o.engine().js();
    let width = js.get(r, "width").number() as u32;
    let height = js.get(r, "height").number() as u32;
    size(width, height).ok()?;
    let bytes = js.get(r, "data");
    let mut rgba = js.with(|c| {
        let v = js.to_js(c, &bytes);
        c.bytes(v).filter(|b| b.len() == width as usize * height as usize * 4).map(<[u8]>::to_vec)
    })?;
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for v in &mut p[..3] {
            *v = ((u16::from(*v) * a + 127) / 255) as u8
        }
    }
    Some(Pixels { width, height, rgba: rgba.into() })
}
fn straight(p: &mut [u8; 4]) {
    let a = u16::from(p[3]);
    if a > 0 && a < 255 {
        for c in &mut p[..3] {
            *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8
        }
    }
}
fn extract(p: &Pixels, r: Rect) -> Result<Vec<u8>, Error> {
    let (w, h) = (r.w as u32, r.h as u32);
    size(w, h)?;
    let mut bytes = vec![0; w as usize * h as usize * 4];
    let x = r.x as i64;
    let start = x.clamp(0, p.width.into());
    let end = x.saturating_add(w.into()).clamp(0, p.width.into());
    if end <= start {
        return Ok(bytes);
    }
    let count = (end - start) as usize * 4;
    for y in 0..h {
        let sy = (r.y as i64).saturating_add(y.into());
        if !(0..i64::from(p.height)).contains(&sy) {
            continue;
        }
        let at = (sy as usize * p.width as usize + start as usize) * 4;
        let dst = (y as usize * w as usize + (start - x) as usize) * 4;
        bytes[dst..dst + count].copy_from_slice(&p.rgba[at..at + count]);
    }
    bytes.as_chunks_mut::<4>().0.iter_mut().for_each(straight);
    Ok(bytes)
}
pub(super) fn get(o: &Obj, a: &[Value]) -> R {
    let Some(canvas) = o.parent().filter(|_| a.len() >= 4) else { return Ok(Value::Null) };
    let r = rect(&numbers(o, a, 0, 4, 0)?);
    if r.is_empty() || ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
        return Err(Error::new("getImageData(): Invalid arguments"));
    }
    let p = state(o).pixels(&canvas)?;
    Ok(data(o, r.w as u32, r.h as u32, &extract(&p, r)?))
}
pub(super) fn create(o: &Obj, a: &[Value]) -> R {
    let (w, h) = if let [v] = a {
        if let Value::Js(r) = v {
            let js = o.engine().js();
            (js.get(r, "width").number() as u32, js.get(r, "height").number() as u32)
        } else if let Some((source, _, r)) = picture(o, v)
            && let Some(copied) = source.read(|p| extract(p, r).map(|px| data(o, p.width, p.height, &px)))
        {
            return copied;
        } else {
            return Ok(Value::Null);
        }
    } else if a.len() < 2 {
        return Ok(Value::Undefined);
    } else {
        let a = numbers(o, a, 0, 2, 0)?;
        let (w, h) = (num(&a, 0) as u32, num(&a, 1) as u32);
        if w == 0 || h == 0 {
            return Err(Error::new("createImageData(): invalid arguments"));
        }
        (w, h)
    };
    size(w, h)?;
    Ok(data(o, w, h, &vec![0; w as usize * h as usize * 4]))
}
pub(super) fn put(o: &Obj, a: &[Value]) -> R {
    if a.len() < 7 {
        return Ok(Value::Undefined);
    }
    let Some(p) = a.first().and_then(|v| image_data(o, v)) else { return Err(Error::new("expected ImageData")) };
    let a = &numbers(o, a, 1, 6, 1)?;
    if a[1..7].iter().any(|v| !v.number().is_finite()) {
        return Err(Error::new("putImageData() : Invalid arguments"));
    }
    let dirty = rect(&a[3..]);
    let normalized = Rect::new(dirty.x.min(dirty.right()), dirty.y.min(dirty.bottom()), dirty.w.abs(), dirty.h.abs());
    let crop = normalized.intersect(Rect::new(0., 0., p.width.into(), p.height.into()));
    if crop.is_empty() {
        return Ok(Value::Undefined);
    }
    // Qt applies the source rectangle to a copy already cropped to that
    // rectangle. Sample the resulting subregion without making the copy.
    let src = crop.intersect(crop.translate(crop.x, crop.y));
    if src.is_empty() {
        return ok(o);
    }
    let cmd = ImageCmd {
        source: TextureSource::Pixels(Rc::new(p)),
        src,
        dst: Rect::new(num(a, 1), num(a, 2), src.w, src.h),
        sampling: Default::default(),
        radii: [0.; 4],
        tint: Color::WHITE,
    };
    emit(o, Cmd::from(cmd), state(o).matrix.get(), false)
}
fn export(o: &Obj) -> Result<Rc<Pixels>, Error> {
    let ctx = o.obj(canvas::CONTEXT).ok_or_else(|| Error::new("canvas has no context"))?;
    state(&ctx).pixels(o)
}
pub(super) fn data_url(o: &Obj, a: &[Value]) -> R {
    let (mime, format) = match key(a).to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => ("image/jpeg", ImageFormat::Jpeg),
        "image/webp" => ("image/webp", ImageFormat::WebP),
        _ => ("image/png", ImageFormat::Png),
    };
    let p = export(o)?;
    let mut rgba = p.rgba.to_vec();
    if format != ImageFormat::Jpeg {
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(straight);
    }
    let mut img = DynamicImage::ImageRgba8(RgbaImage::from_raw(p.width, p.height, rgba).unwrap());
    // What shows through is black, as Qt has it.
    if format == ImageFormat::Jpeg {
        img = img.into_rgb8().into();
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    img.write_to(&mut bytes, format).map_err(|e| Error::new(e.to_string()))?;
    Ok(Value::str(format!("data:{mime};base64,{}", STANDARD.encode(bytes.into_inner()))))
}
pub(super) fn save_file(o: &Obj, a: &[Value]) -> R {
    let mut p = export(o)?;
    if let Some(s) = a.get(1).and_then(Value::as_size)
        && !s.is_empty()
    {
        size(s.w as u32, s.h as u32)?;
        let own = Pixels { width: p.width, height: p.height, rgba: p.rgba.to_vec().into() };
        p = Rc::new(crate::decode::resize(own, s.w as u32, s.h as u32));
    }
    let path = crate::decode::target(&key(a)).map_err(Error::new)?;
    Ok(Value::Bool(crate::decode::save(&p, &path).is_ok()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Works out each operation at once, from what tiny-skia covers of a path but with blending of its own.
    pub struct Reference(u32, Vec<[f32; 4]>);
    impl Reference {
        pub fn new(w: u32, h: u32) -> Self {
            Self(w, vec![[0.; 4]; (w * h) as usize])
        }
        /// How far apart two channels are at most.
        pub fn off(&self, rgba: &[u8]) -> f32 {
            let (a, b) = (self.1.iter().flatten(), rgba.iter());
            a.zip(b).map(|(a, b)| (a * 255. - f32::from(*b)).abs()).fold(0., f32::max)
        }
        fn covered(&self, command: &Cmd, place: Affine) -> Vec<f32> {
            let mut all = Pixmap::new(self.0, self.1.len() as u32 / self.0).unwrap();
            let (white, t) = (sk::Paint { anti_alias: true, ..Default::default() }, transform(place));
            match command {
                Cmd::Rect(r) => {
                    // Upright, and covers its exact share of each pixel.
                    let (r, height) = (place.map_rect(r.rect), all.height());
                    let share = |from: f64, to: f64, at: u32| {
                        ((to.min(f64::from(at) + 1.) - from.max(at.into())) as f32).clamp(0., 1.)
                    };
                    let mut part = vec![0.; self.1.len()];
                    for y in r.y.max(0.) as u32..(r.bottom().ceil().max(0.) as u32).min(height) {
                        for x in r.x.max(0.) as u32..(r.right().ceil().max(0.) as u32).min(self.0) {
                            part[(y * self.0 + x) as usize] = share(r.y, r.bottom(), y) * share(r.x, r.right(), x);
                        }
                    }
                    return part;
                }
                Cmd::Path(p) => {
                    let path = shape(&p.path).unwrap();
                    match &p.stroke {
                        Some((_, s)) => all.stroke_path(&path, &white, &pen(s), t, None),
                        None => all.fill_path(&path, &white, sk::FillRule::Winding, t, None),
                    }
                }
                _ => unreachable!(),
            }
            all.pixels().iter().map(|p| f32::from(p.alpha()) / 255.).collect()
        }
        pub fn draw(&mut self, ctx: &Obj, command: &Cmd, place: Affine, color: Color, clear: bool) {
            let mode = if clear { Clear } else { blend(&ctx.string(ctx::MODE)).unwrap() };
            let mut part = self.covered(command, place);
            for clip in state(ctx).clips.borrow().iter() {
                let clip = self.covered(&Cmd::from(clip.clone()), Affine::IDENTITY);
                part.iter_mut().zip(clip).for_each(|(p, c)| *p *= c);
            }
            let a = color.a * ctx.num(ctx::ALPHA) as f32;
            let s = [color.r * a, color.g * a, color.b * a, a];
            // Nothing changes where none of it is.
            for (d, part) in self.1.iter_mut().zip(part).filter(|(_, part)| *part > 0.) {
                let (under, da) = (*d, d[3]);
                for ((d, s), under) in d.iter_mut().zip(s).zip(under) {
                    if mode == Plus {
                        *d = (s * part + under).min(1.);
                        continue;
                    }
                    let new = match mode {
                        SourceOver => s + under * (1. - a),
                        Source => s,
                        Clear => 0.,
                        DestinationOut => under * (1. - a),
                        Xor => s * (1. - da) + under * (1. - a),
                        _ => unreachable!(),
                    };
                    *d = new * part + under * (1. - part);
                }
            }
        }
    }
}
