//! Turns display lists into batches of instances, in painter's order.
//!
//! What Rune's quad draws exactly goes to Rune: upright rectangles, shadows and glyphs under at most one rounded
//! clip. The rest goes to `quad.wgsl`.

use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use bytemuck::Zeroable;
use dux_scene::{
    Affine, Cap, Clip, Cmd, Color, DisplayList, ImageCmd, Paint, Path, PathCmd, Point, Rect, RectCmd, Sampling,
    ShadowCmd, Spread, Stroke, TextCmd, TextureDef, TextureSource,
};
use rune_gpu as gpu;
use rune_paint::{Instance, KIND_GLYPH, KIND_IMAGE, KIND_RECT, KIND_SHADOW};
use smallvec::SmallVec;

use super::batch::{Area, Batches, Drawn, Step, meet, push, shrink, size, union};
use super::cover::{WORTH, around, holds, meeting, uncover, videos};
use super::damage::{Mark, Marks, Region, hash, mix};
use super::images::{Bind, Images, View};
use super::later::Shape;
use super::lists::{Base, Lists, Replay, Trace};
use super::masks::{Masks, Style};
use super::parked::Parked;
use super::quad::{self, ClipNode, Fill, Glyph, Look, Quad, QuadPipeline, ink};
use super::reach::{is_out, near};
use super::shader::{ShaderOp, Shaders};
use super::{DeviceClip, Parts};
use crate::gpu::Gpu;
use crate::text::{KIND_FRINGED, RuneText};

#[cfg(feature = "native")]
mod fragment;
#[cfg(feature = "native")]
pub(super) use fragment::draw_fragment;
#[cfg(feature = "native")]
pub use fragment::fragment;
#[cfg(all(test, feature = "native"))]
pub(super) use fragment::ours_and_runes;

pub(crate) enum Op {
    /// Boxes of one colour, all opaque ones or none.
    Fills {
        range: Range<u32>,
        opaque: bool,
    },
    /// Instances of Rune's, and a scissor for a clip its rounded one doesn't hold.
    Rune {
        range: Range<u32>,
        shape: Shape,
        scissor: Option<Area>,
    },
    /// `None` binds nothing in particular: no quad in the range samples an image.
    Quads {
        range: Range<u32>,
        bind: Option<Bind>,
        /// Of all of them.
        look: Look,
    },
    /// Glyphs from a page of Rune's atlas, or those that blend by colour channel.
    Glyphs {
        range: Range<u32>,
        page: Option<u8>,
    },
    Shader {
        op: ShaderOp,
        scissor: Option<Area>,
    },
    /// An effect, with its parameters at `at` in the paints.
    Effect {
        at: u32,
        group: gpu::BindGroup,
        area: Area,
    },
    /// A level of a blur.
    Down {
        at: u32,
        group: gpu::BindGroup,
    },
    /// Boxes or glyphs of a kept list that has them on the GPU.
    Parked(Parked),
    /// What a list came to before, until it is known whether that is seen.
    Kept(Replay),
    /// The textures of other processes in what was drawn into the area just before, until it is known what covers that.
    Shows(Vec<u64>),
}

impl Op {
    /// Whether one draw can do both.
    pub fn joins(&self, next: &Op) -> bool {
        match (self, next) {
            (Op::Quads { bind: Some(a), look: x, .. }, Op::Quads { bind: Some(b), look: y, .. }) => {
                a.key == b.key && x == y
            }
            (Op::Quads { look: Look::Any, .. }, Op::Quads { look: Look::Any, .. }) => true,
            (Op::Glyphs { page: a, .. }, Op::Glyphs { page: b, .. }) => a == b,
            (Op::Fills { opaque: a, .. }, Op::Fills { opaque: b, .. }) => a == b,
            (Op::Rune { shape: x, scissor: a, .. }, Op::Rune { shape: y, scissor: b, .. }) => x == y && a == b,
            _ => false,
        }
    }

    /// Takes over what `next`, which joins it, needs bound.
    pub fn adopt(&mut self, next: Op) {
        if let (Op::Quads { bind: bind @ None, .. }, Op::Quads { bind: image, .. }) = (self, next) {
            *bind = image;
        }
    }

    pub fn range(&self) -> Range<u32> {
        match self {
            Op::Fills { range, .. } | Op::Rune { range, .. } | Op::Quads { range, .. } | Op::Glyphs { range, .. } => {
                range.clone()
            }
            Op::Shader { .. } | Op::Effect { .. } | Op::Down { .. } | Op::Kept(_) | Op::Parked(_) | Op::Shows(_) => {
                0..0
            }
        }
    }

    /// The same for some of what it draws. Not for those that draw but one thing.
    pub(super) fn some(&self, range: Range<u32>) -> Option<Self> {
        Some(match self {
            Op::Fills { opaque, .. } => Op::Fills { range, opaque: *opaque },
            Op::Rune { shape, scissor, .. } => Op::Rune { range, shape: *shape, scissor: *scissor },
            Op::Quads { bind, look, .. } => Op::Quads { range, bind: bind.clone(), look: *look },
            Op::Glyphs { page, .. } => Op::Glyphs { range, page: *page },
            _ => return None,
        })
    }
}

pub(crate) enum Target {
    Frame,
    Texture(gpu::TextureView),
}

pub(crate) struct Pass {
    pub target: Target,
    pub size: (u32, u32),
    pub clear: [f32; 4],
    /// The boxes to draw, one after the other. Without them it draws everything, over the colour.
    pub part: Option<Region>,
    pub ops: Vec<Step>,
}

impl Pass {
    /// What to draw, each with the scissor to set for it if that changes.
    pub fn draws(&self) -> impl Iterator<Item = (Option<[u32; 4]>, &Op)> {
        let whole = [0.0, 0.0, self.size.0 as f32, self.size.1 as f32];
        let boxes = self.part.as_ref().map_or_else(|| vec![whole], |p| p.boxes().to_vec());
        let mut now = None;
        boxes.into_iter().flat_map(|b| self.ops.iter().map(move |s| (b, s))).filter_map(move |(b, s)| {
            let own = match &s.op {
                Op::Rune { scissor, .. } | Op::Shader { scissor, .. } => *scissor,
                Op::Parked(p) => Some(p.clip),
                _ => None,
            };
            let own = own.map_or(b, |own| meeting(b, own));
            if size(meeting(own, s.area)) <= 0.0 {
                return None;
            }
            let cut = [own[0], own[1], own[2] - own[0], own[3] - own[1]].map(|v| v as u32);
            Some(((now.replace(cut) != Some(cut)).then_some(cut), &s.op))
        })
    }
}

/// What a frame draws. Kept between frames for its allocations.
#[derive(Default)]
pub(crate) struct Scene {
    /// As the commands come.
    pub flat: Drawn,
    pub clips: Vec<ClipNode>,
    pub paints: Vec<[f32; 4]>,
    pub passes: Vec<Pass>,
    /// As the passes draw it, and as it is uploaded.
    pub drawn: Drawn,
    /// How many instances the last frame had.
    pub count: usize,
    /// How many of them were taken over from earlier frames.
    pub kept: usize,
    /// How many more are on the GPU already.
    parked: usize,
    /// How far what the GPU keeps is from where it was, each distance once. The first is none.
    pub offsets: Vec<[f32; 2]>,
    pub(super) batches: Batches,
    /// The frame itself: its steps, size and colour, until it is known how much of it to draw.
    frame: Option<(Vec<Step>, (u32, u32), [f32; 4])>,
    /// Some steps are [`Op::Shows`].
    shows: bool,
    /// Of the frame, for what draws the next one.
    pub marks: Marks,
    /// Of a text, until it is known what draws them.
    loose: Vec<Instance>,
    /// Emptied lists, to fill again.
    spare: Vec<Vec<Step>>,
    spare_marks: Vec<Marks>,
    pub(super) hidden: Vec<Step>,
    /// What the frame asked for and didn't get.
    pub problems: BTreeSet<String>,
    /// What draws some of it isn't there yet.
    pub lacks: bool,
    saves: Vec<(Affine, f32)>,
    clip_stack: Vec<ClipState>,
    /// When the last frame was painted.
    last: Option<Instant>,
    /// Everything is drawn whole, to compare with.
    #[cfg(test)]
    pub plainly: bool,
}

/// The opacity from which on a border hides the fill below it. Rune draws the one over the other, and Qt a ring beside
/// the fill.
const BESIDE: f32 = 1e-6;

/// The most pieces that what covers a picture of another process may leave of it.
const PIECES: usize = 16;

/// Of what doesn't tell its bounds.
const ANYWHERE: [f32; 4] = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];

/// Frames further apart than this aren't part of something that moves.
const APART: Duration = Duration::from_millis(100);

impl Scene {
    /// A frame was painted and uploaded. The next one finds the allocations when it is likely to come soon.
    pub fn settle(&mut self) {
        self.count = self.drawn.len() + self.parked;
        let now = Instant::now();
        if self.last.replace(now).is_none_or(|l| now - l > APART) {
            self.release();
        }
    }

    /// Gives back what a large frame took.
    pub fn release(&mut self) {
        self.flat.release();
        self.drawn.release();
        shrink(&mut self.loose);
        self.batches.release();
        self.spare.iter_mut().for_each(shrink);
        self.spare_marks.iter_mut().for_each(Marks::release);
    }

    /// How many emptied lists of each kind there are.
    #[cfg(test)]
    pub fn spares(&self) -> [usize; 3] {
        [self.spare.len(), self.spare_marks.len(), self.batches.spares()]
    }

    /// Nothing moves any more: the emptied lists go as well.
    pub fn rest(&mut self) {
        self.passes.clear();
        self.release();
        self.spare = Vec::new();
        self.spare_marks = Vec::new();
        self.batches.rest();
    }

    fn plainly(&self) -> bool {
        #[cfg(test)]
        return self.plainly;
        #[cfg(not(test))]
        false
    }

    pub fn reset(&mut self) {
        self.flat.clear();
        self.drawn.clear();
        (self.kept, self.parked) = (0, 0);
        self.offsets.clear();
        self.offsets.push([0.0; 2]);
        self.clips.clear();
        // Index 0 means none, in both.
        self.clips.push(ClipNode::zeroed());
        self.paints.clear();
        self.paints.push([0.0; 4]);
        let frame = self.frame.take().map(|f| f.0);
        for mut steps in self.passes.drain(..).map(|p| p.ops).chain(frame) {
            steps.clear();
            self.spare.push(steps);
        }
        self.problems.clear();
        self.lacks = false;
        self.shows = false;
        self.saves.clear();
        self.clip_stack.clear();
    }

    /// Adds a pass that a single draw fills.
    pub fn pass_of(&mut self, view: gpu::TextureView, size: (u32, u32), op: Op) {
        // Emptied lists come back once a frame: one made here would be one more each time.
        let mut ops = self.spare.pop().unwrap_or_default();
        ops.push(Step { op, area: [0.0, 0.0, size.0 as f32, size.1 as f32] });
        self.passes.push(Pass { target: Target::Texture(view), size, clear: [0.0; 4], part: None, ops });
    }

    /// Makes the pass of the frame itself, for a target where all but `region` is as it should be.
    pub fn close_frame(&mut self, region: &Region) {
        if let Some((steps, size, clear)) = self.frame.take() {
            self.close(steps, Target::Frame, size, clear, region);
        }
    }

    /// The place in `offsets` for something `by` from where it was.
    fn slot(&mut self, by: [f32; 2]) -> u32 {
        let at = self.offsets.iter().position(|o| *o == by).unwrap_or_else(|| {
            self.offsets.push(by);
            self.offsets.len() - 1
        });
        at as u32
    }

    /// Unpacks what was kept of lists, and leaves out what isn't in `part`.
    fn open(&mut self, steps: &mut Vec<Step>, part: Option<&Region>) {
        let mut all = self.spare.pop().unwrap_or_default();
        steps.drain(..).for_each(|s| self.unpack(s, part, &mut all));
        self.spare.push(std::mem::replace(steps, all));
    }

    fn unpack(&mut self, s: Step, part: Option<&Region>, all: &mut Vec<Step>) {
        if part.is_some_and(|p| !p.meets(&s.area)) {
            return;
        }
        let Step { op, area } = match s.op {
            Op::Kept(replay) => return replay.put(self, &mut |scene, s| scene.unpack(s, part, all)),
            Op::Parked(p) => {
                if let Some(mut p) = p.seen(part) {
                    p.slot = self.slot(p.by);
                    self.parked += p.range.len();
                    self.kept += p.range.len();
                    push(all, Step { op: Op::Parked(p), area: s.area });
                }
                return;
            }
            op => Step { op, area: s.area },
        };
        let whole = op.range();
        let Some(part) = part.filter(|p| whole.len() > 1 && !p.boxes().iter().any(|b| holds(b, &area))) else {
            return push(all, Step { op, area });
        };
        let mut run: Option<(u32, Area)> = None;
        for i in whole.clone() {
            let area = self.flat.area(&op, i as usize).unwrap_or(area);
            if part.meets(&area) {
                run = Some(run.map_or((i, area), |(from, a)| (from, union(a, area))));
            } else if let Some((from, area)) = run.take()
                && let Some(op) = op.some(from..i)
            {
                push(all, Step { op, area });
            }
        }
        if let Some((from, area)) = run
            && let Some(op) = op.some(from..whole.end)
        {
            push(all, Step { op, area });
        }
    }

    /// Takes the [`Op::Shows`] out of `steps`, and gives the textures of which nothing opaque covers all.
    fn seen(&self, steps: &mut Vec<Step>) -> Vec<u64> {
        if !self.shows {
            return Vec::new();
        }
        let mut all: Vec<(Vec<u64>, SmallVec<[Area; PIECES]>)> = Vec::new();
        steps.retain_mut(|s| {
            if let Op::Shows(of) = &mut s.op {
                all.push((std::mem::take(of), SmallVec::from_iter([s.area])));
                return false;
            }
            if all.is_empty() {
                return true;
            }
            let mut cover = |hole: Area| {
                for (_, left) in all.iter_mut().filter(|(_, left)| left.iter().any(|a| meet(a, &hole))) {
                    let pieces = left.iter().flat_map(|a| {
                        let (cut, whole) =
                            if meet(a, &hole) { (Some(around(*a, hole)), None) } else { (None, Some(*a)) };
                        cut.into_iter().flatten().chain(whole)
                    });
                    let pieces: SmallVec<_> = pieces.collect();
                    // In more than this it may as well be seen.
                    if pieces.len() <= PIECES {
                        *left = pieces;
                    }
                }
            };
            match &s.op {
                Op::Fills { range, opaque: true } => {
                    self.flat.fills[range.start as usize..range.end as usize].iter().for_each(|f| cover(f.area()));
                }
                Op::Parked(p) => p.covers().for_each(cover),
                Op::Kept(r) => r.covers(&mut cover),
                op => {
                    let hidden = videos(op).into_iter().flat_map(|r| &self.flat.quads[r]).filter_map(Quad::hides);
                    hidden.for_each(cover);
                }
            }
            true
        });
        let mut seen: Vec<_> = all.into_iter().filter(|(_, left)| !left.is_empty()).flat_map(|(of, _)| of).collect();
        seen.sort_unstable();
        seen.dedup();
        seen
    }

    fn close(&mut self, mut steps: Vec<Step>, target: Target, size: (u32, u32), mut clear: [f32; 4], region: &Region) {
        let part = (!region.covers(size)).then(|| region.clone());
        self.open(&mut steps, part.as_ref());
        let fills = &mut self.flat.fills;
        if let Some(part) = &part {
            let at = fills.len() as u32;
            fills.extend(part.boxes().iter().filter_map(|b| Fill::new(*b, ink(clear), *b)));
            let wiped = |(i, b): (u32, &Area)| Step { op: Op::Fills { range: i..i + 1, opaque: true }, area: *b };
            steps.splice(0..0, (at..).zip(part.boxes()).map(wiped));
        } else if let Some(Step { op: Op::Fills { range, opaque: true }, .. }) = steps.first_mut()
            && let first = &fills[range.start as usize]
            && holds(&first.area(), &[0.0, 0.0, size.0 as f32, size.1 as f32])
        {
            clear = first.color.map(|c| f32::from(c) / 65535.0);
            range.start += 1;
        }
        if !self.plainly() {
            uncover(&mut steps, &mut self.flat, &mut self.hidden);
        }
        let mut ops = self.spare.pop().unwrap_or_default();
        self.batches.order(steps.drain(..), &self.flat, &mut self.drawn, &mut ops);
        self.spare.push(steps);
        self.passes.push(Pass { target, size, clear, part, ops });
    }
}

#[derive(Clone, Copy)]
pub(super) struct ClipState {
    /// Whole device pixels.
    pub rect: [f32; 4],
    /// The innermost rounded or turned clip, 0 for none.
    pub node: u32,
    /// The rounded clip as Rune takes it, when `node` is a single upright one.
    round: Option<DeviceClip>,
    /// Whole pixels that no rounded or turned clip touches.
    pub inner: [f32; 4],
    /// Equal for nodes that clip the same.
    pub key: u64,
}

impl ClipState {
    pub fn is_empty(&self) -> bool {
        self.rect[2] <= self.rect[0] || self.rect[3] <= self.rect[1]
    }

    /// The clip for a Rune instance and the scissor to go with it. `None` where only `quad.wgsl` can clip.
    pub fn for_rune(&self) -> Option<(DeviceClip, Option<Area>)> {
        if self.node == 0 {
            return Some((DeviceClip { rect: self.rect, radii: [0.0; 4] }, None));
        }
        let r = self.round?;
        let c = self.rect;
        let holds = c[0] <= r.rect[0] && c[1] <= r.rect[1] && c[2] >= r.rect[2] && c[3] >= r.rect[3];
        Some((r, (!holds).then_some(c)))
    }
}

pub(crate) struct Flatten<'a> {
    pub gpu: &'a Gpu,
    pub scene: &'a mut Scene,
    pub pipeline: &'a QuadPipeline,
    pub images: &'a mut Images,
    pub masks: &'a mut Masks,
    pub shaders: &'a mut Shaders,
    pub lists: &'a mut Lists,
    /// Something since this was cleared can't be kept for the next paint.
    pub(super) loose: bool,
    pub(super) trace: Trace,
    pub text: &'a RuneText,
    /// Logical to device pixels, for textures without a size of their own.
    pub scale: f64,
    pub(super) steps: Vec<Step>,
    pub(super) m: Affine,
    pub(super) opacity: f32,
    pub(super) clip: ClipState,
    /// Of the target.
    pub(super) size: (u32, u32),
    pub(super) marks: Marks,
    /// What a draw goes by besides the instances it leaves.
    noted: u64,
    /// The pixels of what was drawn since this was cleared.
    pub(super) touched: Option<Area>,
    /// Changes with what all marks go by.
    salt: u64,
}

impl<'a> Flatten<'a> {
    pub fn new(
        gpu: &'a Gpu,
        scene: &'a mut Scene,
        parts: &'a mut Parts,
        text: &'a RuneText,
        scale: f64,
        looks: u64,
    ) -> Self {
        let Parts { quads: pipeline, images, masks, glyphs: _, shaders, lists } = parts;
        let clip = ClipState { rect: [0.0; 4], node: 0, round: None, inner: [0.0; 4], key: 0 };
        // Places in the sheets are given out anew with each generation.
        let salt = mix(mix(looks, masks.generation), text.fringes().generation.number());
        Self {
            gpu,
            scene,
            pipeline,
            images,
            masks,
            shaders,
            lists,
            loose: false,
            trace: Trace::default(),
            text,
            scale,
            steps: Vec::new(),
            m: Affine::IDENTITY,
            opacity: 1.0,
            clip,
            size: (0, 0),
            marks: Marks::default(),
            noted: 0,
            touched: None,
            salt,
        }
    }

    pub fn frame(&mut self, list: &Rc<DisplayList>, base: Affine, size: (u32, u32), clear: Color) {
        let (steps, mut marks, shown) = self.aside(list, base, size);
        self.images.shown = shown;
        std::mem::swap(&mut self.scene.marks, &mut marks);
        self.drop_marks(marks);
        self.scene.frame = Some((steps, size, premultiply(clear, 1.0)));
    }

    fn drop_marks(&mut self, mut marks: Marks) {
        marks.clear();
        self.scene.spare_marks.push(marks);
    }

    /// What `list` draws into a target of its own, and the textures of other processes that are left to see in it.
    fn aside(&mut self, list: &Rc<DisplayList>, base: Affine, size: (u32, u32)) -> (Vec<Step>, Marks, Vec<u64>) {
        let outer = (
            std::mem::replace(&mut self.steps, self.scene.spare.pop().unwrap_or_default()),
            std::mem::replace(&mut self.marks, self.scene.spare_marks.pop().unwrap_or_default()),
            self.m,
            self.opacity,
            self.clip,
            self.size,
            std::mem::take(&mut self.trace),
        );
        self.m = base;
        self.size = size;
        self.opacity = 1.0;
        let whole = [0.0, 0.0, size.0 as f32, size.1 as f32];
        self.clip = ClipState { rect: whole, node: 0, round: None, inner: whole, key: 0 };
        self.cached(list);
        (self.m, self.opacity, self.clip, self.size, self.trace) = (outer.2, outer.3, outer.4, outer.5, outer.6);
        let mut steps = std::mem::replace(&mut self.steps, outer.0);
        let shows = self.scene.seen(&mut steps);
        (steps, std::mem::replace(&mut self.marks, outer.1), shows)
    }

    /// Has the draws of the current mark told apart by `v` too.
    pub(super) fn note(&mut self, v: u64) {
        self.noted = mix(self.noted, v);
    }

    /// Leaves a mark for what `draw` draws.
    fn marked(&mut self, draw: impl FnOnce(&mut Self)) {
        let from = self.scene.base();
        (self.noted, self.touched) = (0, None);
        draw(self);
        if let Some(area) = self.touched.filter(|a| size(*a) > 0.0) {
            self.marks.all.push(Mark { key: self.look(&from), area, inner: 0, far: 0 });
        }
    }

    /// A hash of all that was drawn from `from` on. Where the clip's box cuts it the mark's area tells already.
    fn look(&self, from: &Base) -> u64 {
        let (flat, paints) = (&self.scene.flat, &self.scene.paints);
        let mut h = mix(mix(self.salt, self.clip.key), self.noted);
        let outer = |clip: &mut [f32; 4]| *clip = if *clip == self.clip.rect { [0.0; 4] } else { *clip };
        h = hash(h, bytemuck::cast_slice(&flat.fills[from.fills..]));
        for i in &flat.instances[from.instances..] {
            let mut i = *i;
            outer(&mut i.clip);
            if i.params[1] == KIND_IMAGE {
                // An emoji can be elsewhere in each frame. The text was noted.
                i.uv = [0.0; 4];
            }
            h = hash(h, bytemuck::bytes_of(&i));
        }
        let (quads, glyphs) = (&flat.quads[from.quads..], &flat.glyphs[from.glyphs..]);
        for q in quads {
            let mut q = *q;
            outer(&mut q.clip);
            q.refs[1] = q.refs[1].saturating_sub(from.paints as u32);
            q.refs[2] = 0;
            h = hash(h, bytemuck::bytes_of(&q));
        }
        h = glyphs.iter().fold(h, |h, g| hash(h, bytemuck::bytes_of(&g.apart(from.paints as u32))));
        if !(quads.is_empty() && glyphs.is_empty()) {
            h = hash(h, bytemuck::cast_slice(&paints[from.paints..]));
        }
        h
    }

    pub(super) fn list(&mut self, list: &DisplayList) {
        let (saves, clips) = (self.scene.saves.len(), self.scene.clip_stack.len());
        let state = (self.m, self.opacity, self.clip);
        for cmd in &list.cmds {
            match cmd {
                Cmd::Save { transform, opacity } => {
                    self.scene.saves.push((self.m, self.opacity));
                    self.m = self.m.then_inner(*transform);
                    self.opacity *= opacity;
                }
                Cmd::Restore if self.scene.saves.len() > saves => {
                    (self.m, self.opacity) = self.scene.saves.pop().expect("checked");
                }
                Cmd::PushClip(clip) => {
                    self.scene.clip_stack.push(self.clip);
                    self.push_clip(clip);
                }
                Cmd::PopClip if self.scene.clip_stack.len() > clips => {
                    self.clip = self.scene.clip_stack.pop().expect("checked");
                }
                Cmd::Restore | Cmd::PopClip => self.problem("a display list with more ends than starts"),
                // A texture is drawn even when the command that uses it is out of sight or comes later.
                Cmd::Texture(def) => self.texture(def),
                Cmd::List(l) => self.cached(l),
                Cmd::Child { transform, opacity, list } => {
                    let around = (self.m, self.opacity);
                    self.m = self.m.then_inner(*transform);
                    self.opacity *= opacity;
                    self.cached(list);
                    (self.m, self.opacity) = around;
                }
                Cmd::Group(l) => self.group(l),
                _ if self.opacity <= 0.0 || self.clip.is_empty() => {}
                Cmd::Boxes(all) => self.boxes(all, true),
                _ => self.one(cmd, true),
            }
        }
        self.scene.saves.truncate(saves);
        self.scene.clip_stack.truncate(clips);
        (self.m, self.opacity, self.clip) = state;
    }

    /// Draws a command that is no list, clip or texture, with a mark for it or without.
    pub(super) fn one(&mut self, cmd: &Cmd, marks: bool) {
        let clip = self.clip;
        if clip.node != 0
            // Text and shadows look a little different with the shader for nested clips.
            && (!self.scene.plainly() || matches!(cmd, Cmd::Text(_) | Cmd::Shadow(_)))
            && let Some(r) = drawn_box(cmd)
            && let area = pixels(self.m, self.m.map_rect(r), clip.rect)
            && holds(&clip.inner, &area)
        {
            self.trace.unclipped(Some(area));
            (self.clip.node, self.clip.round, self.clip.key) = (0, None, 0);
        }
        if marks {
            self.marked(|f| f.draw(cmd))
        } else {
            self.draw(cmd)
        }
        if !self.images.sees.is_empty() {
            let area = drawn_box(cmd).map_or(self.clip.rect, |r| self.reach(self.m.map_rect(r)));
            self.note_seen(area);
        }
        self.clip = clip;
    }

    /// Notes that what was just drawn into `area` has textures of other processes in it.
    fn note_seen(&mut self, area: Area) {
        let of = std::mem::take(&mut self.images.sees);
        if !of.is_empty() && size(area) > 0.0 {
            self.scene.shows = true;
            self.steps.push(Step { op: Op::Shows(of), area });
        }
    }

    fn draw(&mut self, cmd: &Cmd) {
        match cmd {
            #[cfg(feature = "native")]
            Cmd::Fragment { rect, data } => self.fragment(cmd, *rect, data.as_ref()),
            #[cfg(not(feature = "native"))]
            Cmd::Fragment { .. } => self.problem("unknown display list fragment"),
            Cmd::Rect(r) => self.rect(r),
            Cmd::Boxes(all) => self.boxes(all, false),
            Cmd::Shadow(s) => self.shadow(s),
            Cmd::Image(i) => self.image(i),
            Cmd::Text(t) => self.text(t),
            Cmd::Path(p) => self.path(p),
            Cmd::Shader(s) => self.shader(s),
            Cmd::Effect(e) => self.effect(e),
            _ => {}
        }
    }

    pub(super) fn problem(&mut self, what: impl Into<String>) {
        self.loose = true;
        self.scene.problems.insert(what.into());
    }

    pub(super) fn push_clip(&mut self, clip: &Clip) {
        let [a, b, c, d, ..] = self.m.0;
        let r = self.m.map_rect(clip.rect);
        let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, r.right() as f32, r.bottom() as f32);
        let square = clip.radii.iter().all(|r| *r <= 0.0);
        let upright = (b == 0.0 && c == 0.0) || (a == 0.0 && d == 0.0);
        if clip.rect.is_empty() {
            self.clip.rect = [0.0; 4];
            return;
        }
        // Qt's scissor: edges round to whole pixels. Otherwise only a bound, and the node does the clipping.
        let bound = if square && upright {
            [round(x0), round(y0), round(x1), round(y1)]
        } else {
            [x0.floor(), y0.floor(), x1.ceil(), y1.ceil()]
        };
        self.bound_clip(bound);
        if (square && upright) || self.clip.is_empty() {
            return;
        }
        let Some(inv) = self.m.inverse() else {
            self.clip.rect = [0.0; 4];
            return;
        };
        self.clip.inner = if b == 0.0 && c == 0.0 {
            // The box whose corners lie on the largest arc, and a pixel for its soft edge.
            let r = clip.radii.iter().fold(0.0, |most: f64, r| most.max(*r)).min(clip.rect.w.min(clip.rect.h) / 2.0);
            let [x, y] = [a, d].map(|s| (r * s.abs() * (1.0 - std::f64::consts::FRAC_1_SQRT_2)) as f32 + 1.0);
            meeting(self.clip.inner, [(x0 + x).ceil(), (y0 + y).ceil(), (x1 - x).floor(), (y1 - y).floor()])
        } else {
            [0.0; 4]
        };
        let radii = fit_radii(clip.radii, clip.rect);
        let parent = self.clip.node;
        self.clip.node = self.scene.clips.len() as u32;
        let mut node = ClipNode {
            m: [inv.0[0] as f32, inv.0[1] as f32, inv.0[2] as f32, inv.0[3] as f32],
            t: [inv.0[4] as f32, inv.0[5] as f32, 0.0, 0.0],
            rect: edges(clip.rect),
            radii,
        };
        self.clip.key = hash(self.clip.key, bytemuck::bytes_of(&node));
        node.t[2] = parent as f32;
        self.scene.clips.push(node);
        let plain = parent == 0 && b == 0.0 && c == 0.0 && a == d && a > 0.0;
        self.clip.round = plain.then(|| DeviceClip { rect: [x0, y0, x1, y1], radii: radii.map(|r| r * a as f32) });
    }

    pub(super) fn texture(&mut self, def: &TextureDef) {
        self.loose = true;
        if self.images.stays(def) {
            return;
        }
        let r = def.source_rect;
        let id = self.images.defined(def.id, def.size.is_some());
        let max = self.gpu.max_texture();
        let size = def.size.unwrap_or_else(|| {
            let px = |v: f64| (v * self.scale).ceil().clamp(0.0, f64::from(u32::MAX)) as u32;
            (px(r.w), px(r.h))
        });
        if size.0 == 0 || size.1 == 0 || r.is_empty() {
            self.images.forget(id);
            return;
        }
        if size.0 > max || size.1 > max {
            self.problem(format!("a texture of {}x{} is over this GPU's {max} pixels", size.0, size.1));
            self.images.forget(id);
            return;
        }
        if self.images.fresh(self.gpu, id, size, def) {
            return;
        }
        // Ahead of the texture itself: what `list` defines for its own use.
        let base =
            Affine::scale(f64::from(size.0) / r.w, f64::from(size.1) / r.h).then_inner(Affine::translate(-r.x, -r.y));
        let around = self.images.take_asked(Vec::new());
        let (mut steps, mut marks, shows) = self.aside(&def.list, base, size);
        let asked = self.images.take_asked(around);
        if steps.is_empty() {
            if !self.masks.full && !self.text.fringes().full {
                self.images.forget(id);
            }
            self.drop_marks(marks);
            self.scene.spare.push(steps);
            return;
        }
        let target = self.images.target(self.gpu, id, size, def, &mut marks);
        self.images.note_within(id, def, asked, shows);
        self.drop_marks(marks);
        let views = match target {
            Some((views, region)) => {
                self.scene.close(steps, Target::Texture(views[0].clone()), size, [0.0; 4], &region);
                views
            }
            None => {
                steps.clear();
                self.scene.spare.push(steps);
                Vec::new()
            }
        };
        if self.text.restless() {
            self.images.expire(id);
        }
        for level in 1..views.len() {
            let half = |v: u32| (v >> level).max(1);
            let to = (half(size.0), half(size.1));
            let bind = self.images.level_bind(self.gpu, self.pipeline, &views[level - 1]);
            self.copy(bind, views[level].clone(), to);
        }
    }

    /// A pass of its own that fills `target` with an image.
    fn copy(&mut self, bind: Bind, target: gpu::TextureView, size: (u32, u32)) {
        let at = self.scene.drawn.quads.len() as u32;
        let whole = [0.0, 0.0, size.0 as f32, size.1 as f32];
        let mut q = Quad {
            m: [1.0, 0.0, 0.0, 1.0],
            rect: whole,
            fill: [1.0; 4],
            uv: [0.0, 0.0, 1.0, 1.0],
            clip: whole,
            refs: [quad::IMAGE, 0, 0, 0],
            ..Quad::zeroed()
        };
        q.set_planes(bind.planes);
        self.scene.drawn.quads.push(q);
        let op = Op::Quads { range: at..at + 1, look: q.look(), bind: Some(bind) };
        self.scene.pass_of(target, size, op);
    }

    pub(super) fn group(&mut self, l: &Rc<DisplayList>) {
        let mut area = None;
        if self.opacity > 0.0 && self.opacity < 1.0 && !self.clip.is_empty() {
            extent(l, self.m, self.clip.rect, &mut area);
        }
        let Some([x0, y0, x1, y1]) = area else { return self.cached(l) };
        self.loose = true;
        let size = ((x1 - x0) as u32, (y1 - y0) as u32);
        let (view, bind, whole) = self.images.scratch(self.gpu, self.pipeline, size);
        // Whole pixels away, so that all lands on the pixels it would without the detour.
        let base = Affine::translate(f64::from(-x0), f64::from(-y0)).then_inner(self.m);
        let (steps, marks, shows) = self.aside(l, base, size);
        let look = marks.content();
        self.drop_marks(marks);
        self.scene.close(steps, Target::Texture(view), size, [0.0; 4], &Region::whole(size));
        let q = Quad {
            m: [1.0, 0.0, 0.0, 1.0],
            rect: [x0, y0, x1, y1],
            fill: [self.opacity; 4],
            uv: [0.0, 0.0, size.0 as f32 / whole.0 as f32, size.1 as f32 / whole.1 as f32],
            clip: self.clip.rect,
            refs: [quad::IMAGE, 0, self.clip.node, 0],
            ..Quad::zeroed()
        };
        self.marked(|f| {
            f.note(look);
            f.place_quad(q, Affine::IDENTITY, Some(bind));
        });
        self.images.sees = shows;
        self.note_seen([x0, y0, x1, y1]);
    }

    pub(super) fn bound_clip(&mut self, bound: Area) {
        let o = self.clip.rect;
        // One just as large would be taken for the one around it.
        self.trace(if bound == o { [f32::NAN; 4] } else { bound });
        self.clip.rect = meeting(o, bound);
    }

    /// The box in device pixels is clear of the clip.
    pub(super) fn culled(&mut self, r: Rect) -> bool {
        self.trace(edges(if self.m.is_axis_aligned() { r } else { r.inflate(1.0) }));
        self.is_out(r)
    }

    pub(super) fn is_out(&self, r: Rect) -> bool {
        is_out(r, &self.clip.rect)
    }

    fn rect(&mut self, r: &RectCmd) {
        if r.rect.is_empty() || self.culled(self.m.map_rect(r.rect)) {
            return;
        }
        if !self.rune_rect(r) {
            let fill = self.paint(&r.fill);
            let mut q = self.quad(quad::RECT, r.rect, r.radii);
            (q.fill, q.refs[1]) = fill;
            q.border = premultiply(r.border_color, self.opacity);
            q.params[2] = r.border.max(0.0) as f32;
            q.refs[3] = u32::from(r.antialias || !self.m.is_axis_aligned());
            self.push_quad(q, None);
        }
    }

    /// Draws each as [`Self::rect`] does, with a mark of its own or without.
    fn boxes(&mut self, all: &[(Rect, Color)], marks: bool) {
        let [a, b, c, d, ..] = self.m.0;
        let direct = b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0 && self.clip.node == 0 && !self.scene.plainly();
        // As `look` has it for one box.
        let look = mix(mix(self.salt, self.clip.key), 0);
        let mut last = (Color::TRANSPARENT, [0; 4]);
        for &(rect, color) in all.iter().filter(|b| !b.0.is_empty()) {
            let at = self.m.map_rect(rect);
            let dev = edges(at);
            // What is on whole pixels is but one box of plain ones: see `split`.
            if !direct || dev.iter().any(|v| v.fract() != 0.0) || dev[2] - dev[0] < 1.0 || dev[3] - dev[1] < 1.0 {
                let (radii, fill, border_color) = ([0.0; 4], Paint::Solid(color), Color::TRANSPARENT);
                let cmd = Cmd::from(RectCmd { rect, radii, fill, border: 0.0, border_color, antialias: true });
                self.one(&cmd, marks);
                continue;
            }
            if self.culled(at) {
                continue;
            }
            if last.0 != color {
                last = (color, ink(premultiply(color, self.opacity)));
            }
            if last.1[3] == 0 {
                continue;
            }
            let Some(f) = Fill::new(dev, last.1, self.clip.rect) else { continue };
            let (n, area) = (self.scene.flat.fills.len() as u32, f.area());
            self.scene.flat.fills.push(f);
            self.push_step(Op::Fills { range: n..n + 1, opaque: f.is_opaque() }, area);
            if marks {
                let key = hash(look, bytemuck::bytes_of(&f));
                self.marks.all.push(Mark { key, area, inner: 0, far: 0 });
            }
        }
    }

    /// Draws the rectangle with Rune if that gives the same pixels.
    fn rune_rect(&mut self, r: &RectCmd) -> bool {
        let [a, b, c, d, ..] = self.m.0;
        if b != 0.0 || c != 0.0 || a <= 0.0 || d <= 0.0 {
            return false;
        }
        let square = r.radii.iter().all(|r| *r <= 0.0);
        if !square && (a != d || !r.antialias) {
            return false;
        }
        let border = premultiply(r.border_color, self.opacity);
        // One that is as good as clear wouldn't hide the fill.
        if r.border > 0.0 && (border[3] < 0.001 || a != d) {
            return false;
        }
        let Paint::Solid(fill) = r.fill else { return false };
        let fill = premultiply(fill, self.opacity);
        let mut dev = edges(self.m.map_rect(r.rect));
        let radii = fit_radii(r.radii, r.rect).map(|r| r * a as f32);
        let mut bw = (r.border.max(0.0) * a) as f32;
        if !r.antialias {
            // The pixels whose centres are inside.
            let first = |v: f32| (v - 0.5 - 0.001).ceil();
            let snap = |e: [f32; 4]| e.map(first);
            let inner = snap([dev[0] + bw, dev[1] + bw, dev[2] - bw, dev[3] - bw]);
            dev = snap(dev);
            if dev[2] <= dev[0] || dev[3] <= dev[1] {
                return true;
            }
            if bw > 0.0 {
                let w = inner[0] - dev[0];
                if [inner[1] - dev[1], dev[2] - inner[2], dev[3] - inner[3]] != [w; 3] {
                    return false;
                }
                bw = w;
            }
        } else if dev[2] - dev[0] < 1.0
            || dev[3] - dev[1] < 1.0
            || (r.radii.iter().any(|r| *r <= 0.0) && dev.iter().any(|v| v.fract() != 0.0))
        {
            // Thinner than a pixel, or a sharp corner inside one: a distance overstates the coverage there.
            return self.split(dev, radii, bw, fill, border, Some(r));
        }
        if self.split(dev, radii, bw, fill, border, (self.clip.node != 0).then_some(r)) {
            return true;
        }
        let Some((clip, scissor)) = self.clip.for_rune() else { return false };
        let mut i = Instance {
            rect: [dev[0], dev[1], dev[2] - dev[0], dev[3] - dev[1]],
            radii,
            fill,
            border: if bw > 0.0 { border } else { [0.0; 4] },
            params: [bw, KIND_RECT, 0.0, BESIDE],
            ..Instance::zeroed()
        };
        clip.apply(&mut i);
        self.push_instance(i, scissor)
    }

    /// Draws the inside of a large box, or all of a sharp one, as plain pixels, and only its rim with a shader that
    /// knows about edges, Rune's or, with the command, ours. `false` where that isn't worth it.
    pub(super) fn split(
        &mut self,
        dev: Area,
        radii: [f32; 4],
        bw: f32,
        fill: [f32; 4],
        border: [f32; 4],
        ours: Option<&RectCmd>,
    ) -> bool {
        let [x0, y0, x3, y3] = dev;
        let over = |a: f32, b: f32| a.max(b).max(bw);
        let mut inside = [
            (x0 + over(radii[0], radii[3])).ceil(),
            (y0 + over(radii[0], radii[1])).ceil(),
            (x3 - over(radii[1], radii[2])).floor(),
            (y3 - over(radii[2], radii[3])).floor(),
        ];
        let mut sharp = dev.map(|v| bw == 0.0 && v.fract() == 0.0);
        if self.clip.node != 0 {
            (inside, sharp) = (meeting(inside, self.clip.inner), [false; 4]);
        }
        let seen = size(meeting(inside, self.clip.rect));
        if self.scene.plainly() || seen < WORTH && !(sharp == [true; 4] && radii == [0.0; 4]) {
            return false;
        }
        let [x1, y1, x2, y2] = inside;
        let out = [x0.floor(), y0.floor(), x3.ceil(), y3.ceil()];
        // Three rows: what is straight and on whole pixels goes to the plain part, the ends to the rim.
        let row = |top: f32, bottom: f32, from: f32, to: f32, plain: bool| {
            let (from, to) = if plain { (from, to) } else { (out[2], out[2]) };
            [[from, top, to, bottom], [out[0], top, from, bottom], [to, top, out[2], bottom]]
        };
        let (left, right) = (if sharp[0] { out[0] } else { x1 }, if sharp[2] { out[2] } else { x2 });
        let rows =
            [row(y1, y2, left, right, true), row(out[1], y1, x1, x2, sharp[1]), row(y2, out[3], x1, x2, sharp[3])];
        let color = ink(fill);
        for [plain, ..] in rows {
            if color[3] == 0 {
                break;
            }
            if let Some(f) = Fill::new(plain, color, self.clip.rect) {
                let at = self.scene.flat.fills.len() as u32;
                self.scene.flat.fills.push(f);
                self.push_step(Op::Fills { range: at..at + 1, opaque: f.is_opaque() }, f.area());
            }
        }
        for rim in rows.iter().flat_map(|r| &r[1..]) {
            let clip = meeting(*rim, self.clip.rect);
            if size(clip) <= 0.0 {
                continue;
            }
            if let Some(r) = ours {
                let mut q = self.quad(quad::RECT, r.rect, r.radii);
                (q.fill, q.border, q.clip) = (fill, border, clip);
                q.params[2] = r.border.max(0.0) as f32;
                q.refs[3] = u32::from(r.antialias);
                self.push_quad(q, None);
                continue;
            }
            let at = self.scene.flat.instances.len() as u32;
            self.scene.flat.instances.push(Instance {
                rect: [x0, y0, x3 - x0, y3 - y0],
                radii,
                fill,
                border: if bw > 0.0 { border } else { [0.0; 4] },
                params: [bw, KIND_RECT, 0.0, BESIDE],
                clip,
                ..Instance::zeroed()
            });
            self.push_step(Op::Rune { range: at..at + 1, shape: Shape::Plain, scissor: None }, clip);
        }
        true
    }

    fn shadow(&mut self, s: &ShadowCmd) {
        let rect = s.rect.inflate(s.spread).translate(s.offset.x, s.offset.y);
        let sigma = s.blur.max(0.0) / 2.0;
        if rect.is_empty() || self.culled(self.m.map_rect(rect.inflate(sigma * 3.0))) {
            return;
        }
        let radii = s.radii.map(|r| if r > 0.0 { (r + s.spread).max(0.0) } else { 0.0 });
        let [a, b, c, d, ..] = self.m.0;
        let fill = premultiply(s.color, self.opacity);
        if sigma * a.hypot(b) > 0.25 {
            if self.pipeline.later.shape(Shape::Shadow).is_some()
                && b == 0.0
                && c == 0.0
                && a == d
                && a > 0.0
                && let Some((clip, scissor)) = self.clip.for_rune()
            {
                let r = self.m.map_rect(rect);
                let mut i = Instance {
                    rect: [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
                    radii: fit_radii(radii, rect).map(|r| r * a as f32),
                    fill,
                    params: [0.0, KIND_SHADOW, (sigma * a) as f32, 0.0],
                    ..Instance::zeroed()
                };
                clip.apply(&mut i);
                i.quad_bounds().into_iter().for_each(|b| self.trace(b));
                self.scene.flat.shadows.push(self.scene.flat.instances.len() as u32);
                self.push_instance(i, scissor);
                return;
            }
            let mut q = self.quad(quad::SHADOW, rect, radii);
            q.fill = fill;
            q.params[3] = sigma as f32;
            self.push_quad(q, None);
        } else {
            let mut q = self.quad(quad::RECT, rect, radii);
            q.fill = fill;
            self.push_quad(q, None);
        }
    }

    /// A texture for a shader or an effect. `None` where there is nothing in it.
    pub(super) fn view(&mut self, source: &TextureSource, sampling: Sampling) -> Option<View> {
        self.loose = true;
        let merged = self.images.merge(self.gpu, self.pipeline, source).map(|m| {
            if let Some((bind, target)) = m {
                let size = bind.size;
                self.copy(bind, target, size);
            }
        });
        match merged.and_then(|()| self.images.view(self.gpu, source, sampling)) {
            Ok(v) => v,
            Err(e) => {
                self.problem(e);
                None
            }
        }
    }

    fn image(&mut self, i: &ImageCmd) {
        let whole = i.src.is_empty();
        let nothing = whole && !matches!(i.source, TextureSource::Texture(_));
        if i.dst.is_empty() || nothing || self.culled(self.m.map_rect(i.dst)) {
            return;
        }
        // The others can become another texture with the list unchanged.
        self.loose |= !matches!(i.source, TextureSource::Pixels(_) | TextureSource::Picture(_));
        let bind = match self.images.bind(self.gpu, self.pipeline, &i.source, i.sampling) {
            Ok(Some(b)) => b,
            Ok(None) => return,
            Err(e) => return self.problem(e),
        };
        let (w, h) = (f64::from(bind.size.0), f64::from(bind.size.1));
        let mut q = self.quad(quad::IMAGE, i.dst, i.radii);
        let part = [i.src.x / w, i.src.y / h, i.src.right() / w, i.src.bottom() / h].map(|v| v as f32);
        q.uv = if whole { [0.0, 0.0, 1.0, 1.0] } else { part };
        q.fill = premultiply(i.tint, self.opacity);
        q.refs[3] = u32::from(q.radii != [0.0; 4] || !self.m.is_axis_aligned());
        q.set_planes(bind.planes);
        self.note(bind.look);
        self.push_quad(q, Some(bind));
    }

    /// Whether text that is drawn into the box at most is out of sight. What is in sight says later what was cut off.
    pub(super) fn hides(&mut self, r: Rect) -> bool {
        let hides = self.is_out(r);
        if hides {
            self.trace(edges(r));
        }
        hides
    }

    fn through_texture(&mut self, cmd: &Cmd, rect: Rect, scale: f64) {
        self.loose = true;
        // Clear pixels around it, for where its edges come to lie between two.
        let rect = rect.inflate(1. / scale);
        let size = ((rect.w * scale).ceil() as u32, (rect.h * scale).ceil() as u32);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let (target, bind, whole) = self.images.scratch(self.gpu, self.pipeline, size);
        let list = Rc::new(DisplayList {
            cmds: vec![Cmd::Save { transform: Affine::IDENTITY, opacity: self.opacity }, cmd.clone(), Cmd::Restore],
        });
        let (steps, marks, shows) =
            self.aside(&list, Affine([scale, 0., 0., scale, -rect.x * scale, -rect.y * scale]), size);
        self.images.sees = shows;
        self.note(marks.content());
        self.drop_marks(marks);
        self.scene.close(steps, Target::Texture(target), size, [0.; 4], &Region::whole(size));
        let mut q = self.quad(quad::IMAGE, rect, [0.; 4]);
        q.fill = [1.; 4];
        q.uv = [0., 0., (rect.w * scale) as f32 / whole.0 as f32, (rect.h * scale) as f32 / whole.1 as f32];
        self.push_quad(q, Some(bind));
    }

    fn text(&mut self, t: &TextCmd) {
        let [a, b, c, d, ..] = self.m.0;
        // Most rows of a long text are far away, and their ink takes a while to find.
        if t.selection.is_none() && self.hides(self.m.map_rect(near(t))) {
            return;
        }
        let bounds = text_box(t);
        let all = self.m.map_rect(bounds);
        if self.hides(all) {
            return;
        }
        // A place on a page can be another glyph's by the next paint.
        self.note(self.text.looks(t));
        if b == 0.0
            && c == 0.0
            && a == d
            && a > 0.0
            && let Some((clip, scissor)) = self.clip.for_rune()
        {
            if let Some(rest) = self.text.stretched_from(t, a, self.scale) {
                self.trace(edges(all));
                let from = self.scene.flat.instances.len();
                let at = (self.m, rest);
                self.text.emit_stretched(t, at, clip.rect, self.opacity, &mut self.scene.flat.instances);
                self.split_glyphs(from, clip, scissor);
                return;
            }
            let from = self.scene.flat.glyphs.len();
            let clips = (self.clip.rect, self.clip.node);
            if let Some(r) = self.text.repeat(t, self.m, clips, self.opacity, &mut self.scene.flat.glyphs) {
                self.trace(r.area.unwrap_or(edges(all)));
                self.note_glyphs(from, r.page);
                return;
            }
            let blocks = if self.is_kept() { 0 } else { self.text.blocks(t) };
            if blocks == 0 {
                return self.lines(t, 0..t.layout.lines().len());
            }
            let text = self.text;
            return self.cached_blocks(
                t,
                blocks,
                |n| text.block(t, n).1.inflate(2.0),
                |f, n| f.lines(t, text.block(t, n).0),
            );
        }
        self.trace(edges(all));
        // Rounding a layer to whole pixels can give its axes different scales.
        // A bitmap glyph has no outline. Rasterize the visible part at a uniform
        // scale and let the image quad handle the transform and outer clip.
        if self.text.has_bitmap_glyphs(t)
            && let Some(inverse) = self.m.inverse()
        {
            let [x, y, right, bottom] = self.clip.rect.map(f64::from);
            let visible = inverse.map_rect(Rect::new(x, y, right - x, bottom - y));
            let rect = bounds.intersect(visible);
            if rect.is_empty() {
                return;
            }
            let limit = f64::from(self.gpu.max_texture()) - 3.;
            let scale = a.hypot(b).max(c.hypot(d)).min(limit / rect.w.max(rect.h));
            if scale > 0. {
                return self.through_texture(&Cmd::from(t.clone()), rect, scale);
            }
        }
        for (path, color) in self.text.outline_path(t) {
            let fill = Some((Paint::Solid(color), dux_scene::FillRule::NonZero));
            self.path(&PathCmd { path: path.into(), fill, stroke: None, antialias: true });
        }
    }

    /// Draws some lines of a text that Rune can clip.
    fn lines(&mut self, t: &TextCmd, lines: Range<usize>) {
        let Some((clip, scissor)) = self.clip.for_rune() else { return };
        let from = self.scene.flat.instances.len();
        let drawn =
            self.text.emit_lines(t, lines.clone(), self.m, clip.rect, self.opacity, &mut self.scene.flat.instances);
        debug_assert!(drawn, "moved and evenly scaled, as checked");
        // Lines out of sight were left out.
        let lines = &t.layout.lines()[lines];
        if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
            let (top, bottom) = (t.origin.y + first.rect.y, t.origin.y + last.rect.bottom());
            let r = edges(self.m.map_rect(Rect::new(0.0, top, 0.0, bottom - top)));
            self.trace([self.clip.rect[0], r[1], self.clip.rect[0], r[3]]);
        }
        let drawn = &self.scene.flat.instances[from..];
        let area = |i: &Instance| {
            let [x, y, w, h] = i.rect;
            if i.params[1] == KIND_RECT { Some([x, y, x + w, y + h]) } else { i.quad_bounds() }.unwrap_or(ANYWHERE)
        };
        if let Some(area) = drawn.iter().map(area).reduce(union) {
            self.trace(area);
        }
        self.split_glyphs(from, clip, scissor);
    }

    /// Queues the instances from `from` on, the glyphs that need no more than their pixels as such.
    fn split_glyphs(&mut self, from: usize, clip: DeviceClip, scissor: Option<Area>) {
        let mut all = std::mem::take(&mut self.scene.loose);
        all.extend(self.scene.flat.instances.drain(from..));
        let (c, node) = (self.clip.rect, self.clip.node);
        // Where a glyph is drawn from. `None` for what is Rune's.
        let kind = |i: &Instance| match i.params[1] {
            KIND_FRINGED => Some(None),
            KIND_GLYPH => Some(Some(i.params[2] as u8)),
            _ => None,
        };
        let stretched = self.scene.paints.len();
        for run in all.chunk_by(|a, b| kind(a) == kind(b)) {
            let Some(page) = kind(&run[0]) else {
                // The place of an emoji holds for a frame.
                self.loose |= run.iter().any(|i| i.params[1] == KIND_IMAGE);
                run.iter().for_each(|i| self.push_other(*i, clip, scissor));
                continue;
            };
            let from = self.scene.flat.glyphs.len();
            let paints = &mut self.scene.paints;
            let cut = |i: &Instance| match i.uv {
                _ if page.is_some() => Glyph::grey(i, c, node, paints),
                [x, y, 0.0, _] => Glyph::cut(i.rect, [x, y], ink(i.fill), c, node),
                from => Glyph::stretched(i.rect, from, ink(i.fill), c, node, paints),
            };
            self.scene.flat.glyphs.extend(run.iter().filter_map(cut));
            self.note_glyphs(from, page);
        }
        // Where those lie in the window is in the paints.
        self.loose |= self.scene.paints.len() > stretched;
        all.clear();
        self.scene.loose = all;
    }

    /// Queues the glyphs from `from` on.
    fn note_glyphs(&mut self, from: usize, page: Option<u8>) {
        self.note(page.map_or(0, |p| u64::from(p) + 1));
        let glyphs = &self.scene.flat.glyphs[from..];
        if let Some(area) = glyphs.iter().map(|g| g.rect.map(f32::from)).reduce(union) {
            let range = from as u32..self.scene.flat.glyphs.len() as u32;
            self.push_step(Op::Glyphs { range, page }, area);
        }
    }

    fn path(&mut self, p: &PathCmd) {
        if p.path.0.is_empty() {
            return;
        }
        let bounds = p.path.control_box();
        if let Some((paint, rule)) = &p.fill {
            self.mask(&p.path, Style::Fill(*rule), paint, bounds, p.antialias);
        }
        if let Some((paint, stroke)) = &p.stroke
            && stroke.width > 0.0
            && !self.line(p)
        {
            self.mask(&p.path, Style::Stroke(stroke), paint, bounds.inflate(half_width(stroke)), p.antialias);
        }
    }

    /// Draws a stroke that is one line without a mask, if its pixels come out the same.
    fn line(&mut self, p: &PathCmd) -> bool {
        let Some(line) = p.line() else { return false };
        let Some(m) = line.axes(self.m) else { return false };
        let (from, to, half) = (line.from, line.to, line.stroke.width / 2.0);
        let past = if line.stroke.cap == Cap::Flat { 0.0 } else { half };
        let radius = if line.stroke.cap == Cap::Round { half } else { 0.0 };
        if radius == 0.0 && (from.x == to.x || from.y == to.y) && self.m.is_axis_aligned() {
            let (along, across) = if from.y == to.y { (past, half) } else { (half, past) };
            let r = Rect::new(from.x.min(to.x), from.y.min(to.y), (to.x - from.x).abs(), (to.y - from.y).abs());
            let r = Rect::new(r.x - along, r.y - across, r.w + along * 2.0, r.h + across * 2.0);
            self.boxes(&[(r, line.color)], false);
            return true;
        }
        let r = Rect::new(-past, -half, line.length() + past * 2.0, half * 2.0);
        let reach = m.map_rect(r).inflate(1.0);
        // Further away its numbers are too coarse for the shader.
        if edges(reach).iter().any(|v| v.is_nan() || v.abs() > FAR) {
            return false;
        }
        self.trace(edges(reach));
        if !self.is_out(reach) {
            let outer = std::mem::replace(&mut self.m, m);
            let mut q = self.quad(quad::LINE, r, [radius; 4]);
            q.fill = premultiply(line.color, self.opacity);
            self.push_quad(q, None);
            self.m = outer;
        }
        true
    }

    fn mask(&mut self, path: &Rc<Path>, style: Style<'_>, paint: &Paint, bounds: Rect, antialias: bool) {
        if self.m.inverse().is_none() {
            return;
        }
        let r = edges(self.m.map_rect(bounds));
        self.trace(r);
        let c = self.clip.rect;
        let w = [r[0].floor().max(c[0]), r[1].floor().max(c[1]), r[2].ceil().min(c[2]), r[3].ceil().min(c[3])];
        if w[2] <= w[0] || w[3] <= w[1] {
            return;
        }
        let Some(at) = self.masks.get(path, style, self.m, w.map(|v| v as i32), antialias) else { return };
        let fill = self.paint(paint);
        let mut q = self.quad(quad::MASK, Rect::default(), [0.0; 4]);
        q.rect = w;
        q.uv = [at.0 as f32 - w[0], at.1 as f32 - w[1], 0.0, 0.0];
        (q.fill, q.refs[1]) = fill;
        self.push_quad(q, None);
    }

    /// The colour, or the index of what `quad.wgsl` works it out from.
    fn paint(&mut self, p: &Paint) -> ([f32; 4], u32) {
        let (head, geometry, focal, stops) = match p {
            Paint::Solid(c) => return (premultiply(*c, self.opacity), 0),
            Paint::Linear { from, to, stops, spread } => {
                ([1.0, spread_of(*spread)], [from.x, from.y, to.x, to.y], Point::default(), stops)
            }
            Paint::Radial { center, radius, focal, focal_radius, stops, spread } => {
                ([2.0, spread_of(*spread)], [center.x, center.y, *radius, *focal_radius], *focal, stops)
            }
            Paint::Conical { center, angle, stops } => {
                ([3.0, 1.0], [center.x, center.y, angle.to_radians(), 0.0], Point::default(), stops)
            }
        };
        let at = self.scene.paints.len() as u32;
        let out = &mut self.scene.paints;
        out.push([head[0], head[1], stops.0.len() as f32, self.opacity]);
        out.push(geometry.map(|v| v as f32));
        out.push([focal.x as f32, focal.y as f32, 0.0, 0.0]);
        for (offset, color) in &stops.0 {
            out.push([*offset, 0.0, 0.0, 0.0]);
            out.push(premultiply(*color, 1.0));
        }
        ([0.0; 4], at)
    }

    fn quad(&self, kind: u32, rect: Rect, radii: [f64; 4]) -> Quad {
        let [a, b, c, d, e, f] = self.m.0;
        Quad {
            m: [a as f32, b as f32, c as f32, d as f32],
            rect: edges(rect),
            radii: fit_radii(radii, rect),
            params: [e as f32, f as f32, 0.0, 0.0],
            clip: self.clip.rect,
            refs: [kind, 0, self.clip.node, 1],
            ..Quad::zeroed()
        }
    }

    pub(super) fn push_quad(&mut self, q: Quad, image: Option<Bind>) {
        self.place_quad(q, self.m, image);
    }

    /// As [`Self::push_quad`], for a quad whose own transform is `m`.
    pub(super) fn place_quad(&mut self, q: Quad, m: Affine, image: Option<Bind>) {
        if q.m[0] * q.m[3] == q.m[1] * q.m[2] {
            return;
        }
        let at = self.scene.flat.quads.len() as u32;
        self.scene.flat.quads.push(q);
        let area = if q.refs[0] == quad::MASK { q.rect } else { pixels(m, q.reach(m), q.clip) };
        self.push_step(Op::Quads { range: at..at + 1, bind: image, look: q.look() }, area);
    }

    /// The pixels something drawn into the box may touch.
    pub(super) fn reach(&self, r: Rect) -> Area {
        pixels(self.m, r, self.clip.rect)
    }

    pub(super) fn push_step(&mut self, op: Op, area: Area) {
        self.touched = Some(self.touched.map_or(area, |a| union(a, area)));
        push(&mut self.steps, Step { op, area });
    }

    /// `false` where what draws it isn't there yet.
    fn push_instance(&mut self, i: Instance, scissor: Option<Area>) -> bool {
        let shape = Shape::of(&i);
        let ready = self.pipeline.later.shape(shape).is_some();
        if ready {
            self.scene.flat.instances.push(i);
            self.note_instances(self.scene.flat.instances.len() - 1, shape, scissor);
        }
        ready
    }

    /// Queues what else is in a text or a native view: boxes, shadows, pictures and colour glyphs.
    fn push_other(&mut self, mut i: Instance, clip: DeviceClip, scissor: Option<Area>) {
        let whole = i;
        clip.apply(&mut i);
        if self.push_instance(i, scissor) {
            return;
        }
        if [KIND_RECT, KIND_SHADOW].contains(&whole.params[1]) {
            self.stand_in(&whole);
        } else {
            self.loose = true;
            self.scene.lacks = true;
        }
    }

    /// Draws a box or a shadow with the shader for quads, in any clip.
    fn stand_in(&mut self, i: &Instance) {
        let [x, y, w, h] = i.rect;
        let is_box = i.params[1] == KIND_RECT;
        // As much of the fill as is seen through the border.
        let seen = 1.0 - (i.border[3] / i.params[3].max(1e-6)).clamp(0.0, 1.0);
        let [width, sigma] = if is_box { [i.params[0], 0.0] } else { [0.0, i.params[2]] };
        let q = Quad {
            m: [1.0, 0.0, 0.0, 1.0],
            rect: [x, y, x + w, y + h],
            radii: i.radii.map(|r| r.min(w.min(h) / 2.0)),
            fill: i.fill,
            border: std::array::from_fn(|c| i.border[c] + i.fill[c] * seen),
            params: [0.0, 0.0, width, sigma],
            clip: self.clip.rect,
            refs: [if is_box { quad::RECT } else { quad::SHADOW }, 0, self.clip.node, 1],
            ..Quad::zeroed()
        };
        self.place_quad(q, Affine::IDENTITY, None);
    }

    /// Queues the instances from `from` on.
    fn note_instances(&mut self, from: usize, shape: Shape, cut: Option<Area>) {
        let (from, to) = (from as u32, self.scene.flat.instances.len() as u32);
        if from != to {
            let whole = self.clip.rect;
            let area = self.scene.flat.instances[from as usize..].iter().map(|i| {
                let [x, y, w, h] = i.rect;
                let r = if i.params[1] == KIND_RECT {
                    [x, y, x + w, y + h]
                } else if let Some(r) = i.quad_bounds() {
                    r
                } else {
                    return whole;
                };
                let [x0, y0, x1, y1] = r.map(f64::from);
                self.reach(Rect::new(x0, y0, x1 - x0, y1 - y0))
            });
            let area = area.reduce(union).unwrap_or(whole);
            self.push_step(Op::Rune { range: from..to, shape, scissor: cut }, area);
        }
    }
}

/// The pixels that something drawn into `r`, or over it once `m` has turned it, may touch within `clip`.
fn pixels(m: Affine, r: Rect, clip: Area) -> Area {
    // The soft edge of what stands upright stays inside of the pixels it cuts.
    let soft = if m.is_axis_aligned() { 0.0 } else { 1.0 };
    let r = edges(r);
    [
        (r[0].floor() - soft).max(clip[0]),
        (r[1].floor() - soft).max(clip[1]),
        (r[2].ceil() + soft).min(clip[2]),
        (r[3].ceil() + soft).min(clip[3]),
    ]
}

/// Grows `all` by the pixels `list` may touch.
fn extent(list: &DisplayList, mut m: Affine, mut clip: Area, all: &mut Option<Area>) {
    let (mut saves, mut clips) = (Vec::new(), Vec::new());
    for cmd in &list.cmds {
        let r = match cmd {
            Cmd::Save { transform, .. } => {
                saves.push(m);
                m = m.then_inner(*transform);
                continue;
            }
            Cmd::Restore => {
                m = saves.pop().unwrap_or(m);
                continue;
            }
            Cmd::PushClip(c) => {
                clips.push(clip);
                clip = pixels(m, m.map_rect(c.rect), clip);
                continue;
            }
            Cmd::PopClip => {
                clip = clips.pop().unwrap_or(clip);
                continue;
            }
            Cmd::Child { transform, list, .. } => {
                extent(list, m.then_inner(*transform), clip, all);
                continue;
            }
            Cmd::List(l) | Cmd::Group(l) => {
                extent(l, m, clip, all);
                continue;
            }
            Cmd::Texture(_) => continue,
            _ => drawn_box(cmd),
        };
        let area = r.map_or(clip, |r| pixels(m, m.map_rect(r), clip));
        if area[0] < area[2] && area[1] < area[3] {
            *all = Some(all.map_or(area, |a| union(a, area)));
        }
    }
}

/// What a command draws into. `None` for those that reach as far as they like.
pub(super) fn drawn_box(cmd: &Cmd) -> Option<Rect> {
    Some(match cmd {
        Cmd::Fragment { rect, .. } => *rect,
        Cmd::Rect(r) => r.rect,
        Cmd::Boxes(all) => all.iter().map(|b| b.0).reduce(|a, b| a.union(b))?,
        Cmd::Shadow(s) => s.rect.inflate(s.spread + s.blur * 1.5).translate(s.offset.x, s.offset.y),
        Cmd::Image(i) => i.dst,
        Cmd::Text(t) => text_box(t),
        Cmd::Path(p) => p.path.control_box().inflate(p.stroke.as_ref().map_or(0.0, |(_, stroke)| half_width(stroke))),
        _ => return None,
    })
}

/// How far from its path a stroke reaches.
fn half_width(s: &Stroke) -> f64 {
    s.width / 2.0 * s.miter_limit.max(std::f64::consts::SQRT_2)
}

pub(super) fn rect_of(t: &TextCmd) -> Rect {
    let s = t.layout.size();
    Rect::new(0.0, 0.0, s.w, s.h)
}

fn text_box(t: &TextCmd) -> Rect {
    t.layout.ink().union(rect_of(t)).translate(t.origin.x, t.origin.y).inflate(2.0)
}

fn spread_of(s: Spread) -> f32 {
    match s {
        Spread::Pad => 0.0,
        Spread::Repeat => 1.0,
        Spread::Reflect => 2.0,
    }
}

/// Device pixels up to which a 32-bit number tells hundredths of one apart.
const FAR: f32 = 16384.0;

/// `qRound`: halves go up.
fn round(v: f32) -> f32 {
    (v + 0.5).floor()
}

pub(super) fn edges(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.right() as f32, r.bottom() as f32]
}

/// As Qt: a radius stops at half of the shorter side.
fn fit_radii(radii: [f64; 4], r: Rect) -> [f32; 4] {
    let most = r.w.min(r.h).max(0.0) / 2.0;
    radii.map(|r| r.clamp(0.0, most) as f32)
}

/// Colours blend in sRGB, so they stay encoded.
pub(crate) fn premultiply(c: Color, opacity: f32) -> [f32; 4] {
    let a = c.a * opacity;
    [c.r * a, c.g * a, c.b * a, a]
}
