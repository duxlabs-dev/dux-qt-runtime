//! What display lists came to, kept to be copied while they are drawn in the same place again, or in one that is whole
//! pixels away.
//!
//! Of lists within lists only the outermost that stays is kept: it holds what is in the others. Where it moves they are
//! kept too, for the list that takes its place once a row comes or goes. Where none stays, as
//! around a long text that scrolls or is typed in, the blocks of lines in such texts are kept the same way.
//!
//! One that moves is recorded with more of it than is in sight, for the next paints to find what they need, and a large
//! one has most of its things on the GPU for good (`parked.rs`): what is around it refers to it.

use std::rc::{Rc, Weak};

use bytemuck::Zeroable;
use dux_scene::{Affine, Cmd, DisplayList, Rect, TextCmd, TextLayout};
use rune_paint::{Instance, KIND_GLYPH, KIND_SHADOW};

use super::batch::{Area, Drawn, Step, push, size, union};
use super::cover::{holds, meeting, uncover};
use super::damage::{Mark, Marks, content, mix};
use super::flatten::{ClipState, Flatten, Op, Scene, edges};
use super::parked::{Kind, LEAST, park};
use super::quad::{self, ClipNode, Fill, Glyph, Quad};
use super::reach::Reach;
use super::unrolled::Unrolled;
use crate::text::{FxMap, Generation};

/// Paints a list may go undrawn before it is dropped. Several windows take turns.
const KEEP: u64 = 60;
/// Paints between two times that what is no longer of use is looked for: that takes as long as there are lists.
const SWEEP: u64 = 16;
/// With this many glyph pages held, all is dropped, so that the atlas can free what is out of use.
const PAGES: u32 = 4;

/// All that a list's instances depend on besides its content.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    m: Affine,
    opacity: f32,
    clip: [f32; 4],
}

impl Place {
    /// How far `to` is, if it is only that, in whole pixels.
    fn way(&self, to: &Place) -> Option<[f32; 2]> {
        let ([a, b, c, d, e, f], [a2, b2, c2, d2, e2, f2]) = (self.m.0, to.m.0);
        let by = [e2 - e, f2 - f];
        let whole = by.map(f64::round);
        let is_whole = (by[0] - whole[0]).abs() < 1e-3 && (by[1] - whole[1]).abs() < 1e-3;
        (is_whole && [a, b, c, d] == [a2, b2, c2, d2] && self.opacity == to.opacity).then_some(whole.map(|v| v as f32))
    }

    /// The same where a recording is of use to the next paint, if that moves as far. `grows` is whether one can have
    /// more than is in sight.
    fn way_with(&self, to: &Place, cut: Cut, grows: bool) -> Option<[f32; 2]> {
        let by = self.way(to)?;
        let stays = |i: usize| by[i] == 0.0 && [self.clip[i], self.clip[i + 2]] == [to.clip[i], to.clip[i + 2]];
        (0..2).all(|i| !cut[i] || stays(i) || (grows && by[i] != 0.0 && by[i].abs() < AHEAD)).then_some(by)
    }
}

/// What is kept, by its address.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    List(usize),
    Text(Block),
}

/// Some lines of a layout, and how they are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Block {
    layout: usize,
    number: u32,
    color: [u32; 4],
    render: u8,
}

impl Block {
    fn of(t: &TextCmd, number: usize) -> Self {
        let color = [t.color.r, t.color.g, t.color.b, t.color.a].map(f32::to_bits);
        let layout = Rc::as_ptr(&t.layout).cast::<()>().addr();
        Self { layout, number: number as u32, color, render: t.render as u8 }
    }
}

/// Keeps an address from being used again.
enum Hold {
    List(Weak<DisplayList>),
    Text(Weak<dyn TextLayout>),
}

impl Hold {
    fn is_alive(&self) -> bool {
        match self {
            Self::List(l) => l.strong_count() > 0,
            Self::Text(l) => l.strong_count() > 0,
        }
    }
}

struct Entry {
    of: Hold,
    /// The latest.
    place: Place,
    /// Recorded when the list shows up a second time: one that changes all the time never does.
    chunk: Option<Rc<Chunk>>,
    /// Once it moved twice in a row to where that is of no use: often it is another list by the next move.
    unrolled: Option<Rc<Unrolled>>,
    /// Since the paint before the latest.
    moved: bool,
    /// Refers to what other lists or paints change.
    loose: bool,
    /// It couldn't be recorded with more than is in sight.
    tight: bool,
    cut: Cut,
    /// Known once it drew nothing.
    reach: Reach,
    used: u64,
}

impl Entry {
    fn new(of: Hold, place: Place, used: u64) -> Self {
        Self {
            of,
            place,
            chunk: None,
            unrolled: None,
            moved: false,
            loose: false,
            tight: false,
            cut: [false; 2],
            reach: Reach::Unknown,
            used,
        }
    }
}

/// Whether what is around a list cut some of it off across and down. It can't be moved that way then.
type Cut = [bool; 2];

/// Across and down, whether some of the box is beside the clip.
fn cut_by(clip: &Area, r: Area) -> Cut {
    [0, 1].map(|i| !(r[i] >= clip[i] && r[i + 2] <= clip[i + 2]))
}

/// Pixels to record ahead of what moves, or half of what is in sight if that is more, and those behind.
const AHEAD: f32 = 256.0;
const BEHIND: f32 = 64.0;

/// Indices are relative to the chunk's own parts, and one more than that where 0 means none.
struct Chunk {
    place: Place,
    cut: Cut,
    around: Around,
    area: Area,
    free: Option<Area>,
    /// Each with whether what is around the list alone clips it.
    instances: Box<[(Instance, bool)]>,
    fills: Box<[Fill]>,
    quads: Box<[Quad]>,
    glyphs: Box<[Glyph]>,
    clips: Box<[ClipNode]>,
    paints: Box<[[f32; 4]]>,
    steps: Box<[Step]>,
    /// Its own, with those of what is in it.
    marks: Rc<Marks>,
    /// The key of the clip it was in.
    clip: u64,
    /// The glyph pages it samples, a bit each.
    pages: u32,
    /// Of the masks and the glyphs of our own, where it samples any.
    masks: Option<u64>,
    lit: Option<Generation>,
    /// Some of it is on the GPU alone.
    parked: bool,
    /// The parked lists in it. It can't move then.
    within: Box<[Key]>,
}

/// The clip around a list, as far as it decides what draws what is in it.
#[derive(Clone, Copy, PartialEq)]
struct Around {
    round: bool,
    /// Whether Rune can clip to it, if with this scissor, and whether it then has round corners.
    rune: Option<bool>,
    scissor: Option<Area>,
}

#[derive(Default)]
pub(crate) struct Lists {
    lists: FxMap<usize, Entry>,
    texts: FxMap<Block, Entry>,
    clock: u64,
    /// The glyph pages that kept drawings sample, a bit each, and maybe some that they did since the last sweep.
    pages: u32,
    /// The lists that took part in this paint by what is kept of them, for one around them to take over.
    held: Vec<Key>,
    /// The latest move of a list, and the paint it was in.
    went: Option<([f32; 2], u64)>,
}

impl Lists {
    pub fn clear(&mut self) {
        self.lists.clear();
        self.texts.clear();
        self.pages = 0;
    }

    fn get(&mut self, key: Key) -> Option<&mut Entry> {
        match key {
            Key::List(at) => self.lists.get_mut(&at),
            Key::Text(b) => self.texts.get_mut(&b),
        }
    }

    fn insert(&mut self, key: Key, e: Entry) {
        match key {
            Key::List(at) => self.lists.insert(at, e),
            Key::Text(b) => self.texts.insert(b, e),
        };
    }

    /// Has the lists in one that is drawn count as drawn.
    fn touch(&mut self, keys: &[Key]) {
        let clock = self.clock;
        for key in keys {
            let Some(e) = self.get(*key) else { continue };
            e.used = clock;
            if let Some(c) = e.chunk.clone() {
                self.touch(&c.within);
            }
        }
    }

    fn reach(&self, list: &DisplayList) -> Reach {
        self.lists.get(&std::ptr::from_ref(list).addr()).map_or(Reach::Unknown, |e| e.reach)
    }

    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Keeps only what the last paint drew.
    pub fn rest(&mut self) {
        let clock = self.clock;
        self.lists.values_mut().for_each(|e| e.unrolled = None);
        self.lists.retain(|_, e| e.used == clock);
        self.lists.shrink_to_fit();
        self.texts.retain(|_, e| e.used == clock);
        self.texts.shrink_to_fit();
    }

    /// Once a paint. Gives the glyph pages that must stay as they are.
    pub fn tick(&mut self) -> u32 {
        self.clock += 1;
        self.held.clear();
        if !self.clock.is_multiple_of(SWEEP) && self.pages.count_ones() < PAGES {
            return self.pages;
        }
        let clock = self.clock;
        let mut pages = 0;
        let mut keep = |e: &Entry| {
            let keep = e.used + KEEP > clock && e.of.is_alive();
            if keep && let Some(c) = &e.chunk {
                pages |= c.pages;
            }
            keep
        };
        self.lists.retain(|_, e| keep(e));
        self.texts.retain(|_, e| keep(e));
        self.pages = pages;
        if pages.count_ones() >= PAGES {
            self.clear();
        }
        self.pages
    }
}

/// Where the parts of a chunk begin in the scene.
#[derive(Clone, Copy)]
pub(super) struct Base {
    pub fills: usize,
    pub instances: usize,
    pub quads: usize,
    pub glyphs: usize,
    pub clips: usize,
    pub paints: usize,
}

const CHUNK: Base = Base { fills: 0, instances: 0, quads: 0, glyphs: 0, clips: 1, paints: 1 };

/// What recording or replaying a chunk changes.
#[derive(Clone, Copy)]
struct Move {
    from: Base,
    to: Base,
    by: [f32; 2],
    /// The clip around the list: its box and node, before and after.
    boxes: [[f32; 4]; 2],
    nodes: [u32; 2],
    scissors: [Option<Area>; 2],
}

/// In a chunk, the node of the clip around it. A number that `f32` has.
const AROUND: u32 = 1 << 30;

/// Whether a list around one is about to be recorded.
#[derive(Clone, Copy, Default, PartialEq)]
enum Within {
    #[default]
    Nothing,
    Still,
    /// It moves, and can't refer to what it doesn't hold.
    Moving,
}

/// What [`Flatten`] notes about the list it is in.
#[derive(Clone, Copy, Default)]
pub(super) struct Trace {
    /// The clip the list came in, and whether that one cut something off.
    edge: [f32; 4],
    cut: Cut,
    within: Within,
    /// What was drawn without the rounded clip around it, as that doesn't touch it.
    free: Option<Area>,
}

impl Trace {
    /// Notes that the rounded clips around `area` were left out for it.
    pub fn unclipped(&mut self, area: Option<Area>) {
        self.free = self.free.into_iter().chain(area).reduce(union);
    }
}

impl Scene {
    pub(super) fn base(&self) -> Base {
        Base {
            fills: self.flat.fills.len(),
            instances: self.flat.instances.len(),
            quads: self.flat.quads.len(),
            glyphs: self.flat.glyphs.len(),
            clips: self.clips.len(),
            paints: self.paints.len(),
        }
    }
}

/// What is kept of a list, and where it is drawn in this paint.
pub(crate) struct Replay {
    chunk: Rc<Chunk>,
    by: [f32; 2],
    clip: ClipState,
    /// It was drawn for this paint.
    new: bool,
}

impl Replay {
    /// Copies it into `scene`. Gives the steps to `push`.
    pub fn put(&self, scene: &mut Scene, push: &mut dyn FnMut(&mut Scene, Step)) {
        let (c, by, kept) = (&*self.chunk, self.by, scene.kept);
        let to = Move {
            from: CHUNK,
            to: scene.base(),
            by,
            boxes: [c.place.clip, self.clip.rect],
            nodes: [AROUND, self.clip.node],
            scissors: [c.around.scissor, Around::of(&self.clip).scissor],
        };
        let outer = self.clip.for_rune().map(|c| c.0);
        let flat = &mut scene.flat;
        let before = flat.len();
        let inside = holds(&self.clip.rect, &moved_box(c.area, by));
        flat.fills.extend(to.fills(&c.fills, inside));
        for (i, is_outer) in &c.instances {
            let mut i = *i;
            match outer {
                Some(clip) if *is_outer => clip.apply(&mut i),
                // The scissor cuts the others.
                _ if i.fade != [0; 4] => i.clip = moved_box(i.clip, by),
                _ => i.clip = meeting(moved_box(i.clip, by), self.clip.rect),
            }
            i.translate_geometry(by[0], by[1]);
            if i.params[1] == KIND_SHADOW {
                flat.shadows.push(flat.instances.len() as u32);
            }
            flat.instances.push(i);
        }
        flat.quads.extend(c.quads.iter().map(|q| to.quad(q)));
        flat.glyphs.extend(to.glyphs(&c.glyphs, inside));
        scene.kept += flat.len() - before;
        scene.clips.extend(c.clips.iter().map(|n| to.clip(n)));
        scene.paints.extend_from_slice(&c.paints);
        c.steps.iter().filter_map(|s| to.step(s)).filter(|s| size(s.area) > 0.0).for_each(|s| push(scene, s));
        if self.new {
            scene.kept = kept;
        }
    }

    /// Gives the boxes in it that hide all below them.
    pub fn covers(&self, each: &mut dyn FnMut(Area)) {
        let c = &*self.chunk;
        let mut put = |a| each(meeting(moved_box(a, self.by), self.clip.rect));
        for s in &c.steps {
            match &s.op {
                Op::Fills { range, opaque: true } => {
                    c.fills[range.start as usize..range.end as usize].iter().for_each(|f| put(f.area()));
                }
                Op::Parked(p) => p.covers().for_each(&mut put),
                Op::Kept(r) => r.covers(&mut put),
                _ => {}
            }
        }
    }

    /// The same in a recording of what is around it, or from there.
    pub(super) fn again(&self) -> Self {
        Self { chunk: self.chunk.clone(), new: false, ..*self }
    }
}

impl Flatten<'_> {
    /// Notes what is about to be drawn into the box.
    pub(super) fn trace(&mut self, r: Area) {
        let c = self.clip.rect;
        if c == self.trace.edge {
            self.add_cut(cut_by(&c, r));
        }
    }

    fn add_cut(&mut self, cut: Cut) {
        for (all, new) in self.trace.cut.iter_mut().zip(cut) {
            *all |= new;
        }
    }

    /// Whether what is drawn now will be kept with what is around it.
    pub(super) fn is_kept(&self) -> bool {
        self.trace.within != Within::Nothing
    }

    pub(super) fn cached(&mut self, list: &Rc<DisplayList>) {
        if self.opacity <= 0.0 || self.clip.is_empty() {
            // Only its textures are drawn then.
            if self.reach_of(list) == Reach::Anywhere {
                self.list(list);
            }
            return;
        }
        let key = Key::List(Rc::as_ptr(list).addr());
        self.keep(key, self.m, || Hold::List(Rc::downgrade(list)), Some(list), |f| f.list(list));
    }

    /// Draws the lines of a text that aren't out of sight, a block at a time. `area` is that of one, and `lines` draws it.
    pub(super) fn cached_blocks(
        &mut self,
        t: &TextCmd,
        blocks: usize,
        area: impl Fn(usize) -> Rect,
        lines: impl Fn(&mut Self, usize),
    ) {
        let at = self.m.then_inner(Affine::translate(t.origin.x, t.origin.y));
        for n in 0..blocks {
            let area = self.m.map_rect(area(n));
            if self.hides(area) {
                continue;
            }
            self.keep(Key::Text(Block::of(t, n)), at, || Hold::Text(Rc::downgrade(&t.layout)), None, |f| lines(f, n));
        }
    }

    /// Draws with `draw`, or what that came to before if it is known by `key` and stays the same but for `m`.
    fn keep(
        &mut self,
        key: Key,
        m: Affine,
        hold: impl FnOnce() -> Hold,
        list: Option<&Rc<DisplayList>>,
        draw: impl Fn(&mut Self),
    ) {
        let place = Place { m, opacity: self.opacity, clip: self.clip.rect };
        let clock = self.lists.clock;
        let within = self.trace.within;
        // How far it moved since the last paint, where a recording is worth it.
        let (mut record, mut grows) = (None, false);
        let (mut moved, mut again) = (false, false);
        let known = self.lists.get(key);
        let is_known = known.is_some();
        let mut went = None;
        if let Some(e) = known {
            e.used = clock;
            let before = std::mem::replace(&mut e.place, place);
            let still = before == place;
            moved = !still;
            again = std::mem::replace(&mut e.moved, moved);
            if let Some(r) = e.reach.out_of(&place.clip, m) {
                e.cut = r.map_or([false; 2], |r| {
                    cut_by(&place.clip, edges(if m.is_axis_aligned() { r } else { r.inflate(1.0) }))
                });
                let cut = e.cut;
                if self.trace.edge == place.clip {
                    self.add_cut(cut);
                }
                return;
            }
            went = if moved { before.way(&place) } else { None };
            // In another place it may hold: a group is a texture for as long as it fades.
            e.loose &= still;
            e.tight &= !still;
            if !e.loose {
                let (masks, lit) = (self.masks.generation, self.text.fringes().generation);
                let chunk = e.chunk.take_if(|c| c.masks.is_none_or(|g| g == masks) && c.lit.is_none_or(|g| g == lit));
                e.chunk = None;
                if let Some(c) = chunk
                    && let Some(by) = c.fits(&place, self.clip.key)
                    && c.around.serves(&self.clip)
                    && !(within == Within::Moving && c.is_apart())
                    && c.free.is_none_or(|a| holds(&self.clip.inner, &meeting(moved_box(a, by), place.clip)))
                {
                    e.chunk = Some(c.clone());
                    self.replay(key, c, by, false);
                    return;
                }
                grows = self.clip.node == 0 && !e.tight;
                if within == Within::Nothing {
                    record = if still { Some([0.0; 2]) } else { before.way_with(&place, e.cut, grows) };
                }
            }
        }
        if !is_known {
            self.lists.insert(key, Entry::new(hold(), place, clock));
            // Something like a row that scrolls into sight, which goes on to move. What is around it is another list
            // whenever a row comes or goes, and has it again from here.
            if within == Within::Nothing
                && let Some((by, _)) = self.lists.went.filter(|w| w.1 + 1 >= clock)
                && list.is_some_and(|l| self.is_new(l, &mut { SMALL }))
            {
                grows = self.clip.node == 0;
                record = Some(by);
            }
        }
        if let Some(by) = went {
            self.lists.went = Some((by, clock));
        }

        let from = (self.scene.base(), self.marks.len(), self.lists.held.len(), self.scene.passes.len());
        let mut tight = false;
        if let Some(by) = record {
            let clip = self.clip;
            let grown = by != [0.0; 2] && grows;
            if grown {
                self.clip.rect = ahead(clip.rect, by);
                self.clip.inner = self.clip.rect;
            }
            let steps = std::mem::take(&mut self.steps);
            let how = if by == [0.0; 2] { Within::Still } else { Within::Moving };
            let (trace, loose) = self.traced(how, from.1, &draw);
            let steps = std::mem::replace(&mut self.steps, steps);
            if self.learn(key, list, from.1) {
                self.clip = clip;
                return self.drawn(key, trace, loose, false);
            }
            let lost = self.masks.full || self.text.fringes().full || self.text.restless();
            let serves = grown || (0..2).all(|i| !trace.cut[i] || by[i] == 0.0);
            let place = Place { clip: self.clip.rect, ..place };
            let chunk = (!loose && !lost && serves).then(|| self.record(from, &steps, place, &trace)).flatten();
            self.clip = clip;
            if let Some(c) = chunk {
                self.back(from);
                for inner in self.lists.held.split_off(from.2) {
                    if by == [0.0; 2]
                        && !c.within.contains(&inner)
                        && let Some(e) = self.lists.get(inner)
                    {
                        e.chunk = None;
                    }
                }
                if let Some(e) = self.lists.get(key) {
                    (e.cut, e.chunk) = (trace.cut, Some(c.clone()));
                }
                self.lists.pages |= c.pages;
                return self.replay(key, c, [0.0; 2], true);
            }
            if !grown {
                steps.into_iter().for_each(|s| self.push_step(s.op, s.area));
                return self.drawn(key, trace, loose, false);
            }
            // What is out of sight is not to be drawn.
            tight = true;
            self.back(from);
            self.lists.held.truncate(from.2);
        }
        // Under round corners it can't be recorded ahead, but by whole pixels most of what is in it can be moved.
        let apart = self.clip.node != 0 && went.is_some();
        let whole = list.filter(|_| moved && again && !apart && within == Within::Nothing);
        if let Some(all) = whole.and_then(|l| self.unroll(key, l)) {
            let (mut trace, loose) = self.traced(within, from.1, |f| f.unrolled(&all));
            // What is out of sight went unseen.
            trace.cut = [true; 2];
            self.learn(key, list, from.1);
            return self.drawn(key, trace, loose, tight);
        }
        let (trace, loose) = self.traced(within, from.1, &draw);
        self.learn(key, list, from.1);
        self.drawn(key, trace, loose, tight);
    }

    /// Works out how far a list goes that drew nothing since `mark`. Whether that is out of sight.
    fn learn(&mut self, key: Key, list: Option<&Rc<DisplayList>>, mark: [usize; 2]) -> bool {
        let Some(list) = list.filter(|_| self.marks.len() == mark) else { return false };
        let reach = Reach::of(list, &|l| self.lists.reach(l));
        if let Some(e) = self.lists.get(key) {
            e.reach = reach;
        }
        reach.out_of(&self.clip.rect, self.m).is_some()
    }

    fn reach_of(&mut self, list: &Rc<DisplayList>) -> Reach {
        let clock = self.lists.clock;
        let known = self.lists.lists.get_mut(&Rc::as_ptr(list).addr());
        if let Some(e) = known {
            e.used = clock;
            if e.reach != Reach::Unknown {
                return e.reach;
            }
        }
        let reach = Reach::of(list, &|l| self.lists.reach(l));
        let place = Place { m: self.m, opacity: self.opacity, clip: self.clip.rect };
        let e = self
            .lists
            .lists
            .entry(Rc::as_ptr(list).addr())
            .or_insert_with(|| Entry::new(Hold::List(Rc::downgrade(list)), place, clock));
        e.reach = reach;
        reach
    }

    /// Whether nothing in it is kept already, there are no more than `left` commands in it, and none draws into a
    /// texture.
    fn is_new(&self, list: &DisplayList, left: &mut usize) -> bool {
        list.cmds.iter().all(|c| {
            let Some(less) = left.checked_sub(1) else { return false };
            *left = less;
            match c {
                Cmd::List(l) | Cmd::Child { list: l, .. } => {
                    !self.lists.lists.contains_key(&Rc::as_ptr(l).addr()) && self.is_new(l, left)
                }
                Cmd::Text(t) => {
                    let blocks = self.text.blocks(t);
                    blocks <= SMALL && (0..blocks).all(|n| !self.lists.texts.contains_key(&Block::of(t, n)))
                }
                Cmd::Texture(_) | Cmd::Group(_) | Cmd::Effect(_) => false,
                _ => true,
            }
        })
    }

    fn unroll(&mut self, key: Key, list: &Rc<DisplayList>) -> Option<Rc<Unrolled>> {
        let e = self.lists.get(key)?;
        if e.unrolled.is_none() {
            e.unrolled = Some(Rc::new(Unrolled::new(list)?));
        }
        e.unrolled.clone()
    }

    /// Draws with `draw`, and puts a mark for all of it ahead of those that leaves. Gives what was noted, and whether
    /// it refers to what others change.
    fn traced(&mut self, within: Within, mark: [usize; 2], draw: impl Fn(&mut Self)) -> (Trace, bool) {
        self.marks.all.push(Mark::default());
        let trace = Trace { edge: self.clip.rect, cut: [false; 2], within, free: None };
        let outer = std::mem::replace(&mut self.trace, trace);
        let loose = std::mem::replace(&mut self.loose, false);
        draw(self);
        let inner = &self.marks.all[mark[0] + 1..];
        if let Some(area) = inner.iter().map(|m| m.area).filter(|a| size(*a) > 0.0).reduce(union) {
            let inner = Mark { key: content(inner), area, inner: inner.len() as u32, far: 0 };
            self.marks.all[mark[0]] = inner;
        } else {
            self.marks.truncate(mark);
        }
        (std::mem::replace(&mut self.trace, outer), std::mem::replace(&mut self.loose, loose))
    }

    /// Notes how a list came out that isn't recorded.
    fn drawn(&mut self, key: Key, trace: Trace, loose: bool, tight: bool) {
        self.trace.unclipped(trace.free);
        if self.trace.edge == self.clip.rect {
            self.add_cut(trace.cut);
        }
        if let Some(e) = self.lists.get(key) {
            (e.loose, e.cut, e.chunk) = (loose, trace.cut, None);
            e.tight |= tight;
        }
        self.loose |= loose;
    }

    /// Forgets what was drawn since `from`.
    fn back(&mut self, (from, marks, _, passes): Start) {
        self.marks.truncate(marks);
        let flat = &mut self.scene.flat;
        flat.fills.truncate(from.fills);
        flat.instances.truncate(from.instances);
        flat.quads.truncate(from.quads);
        flat.glyphs.truncate(from.glyphs);
        let shadows = flat.shadows.partition_point(|s| (*s as usize) < from.instances);
        flat.shadows.truncate(shadows);
        // Textures drawn on the way have theirs there.
        if self.scene.passes.len() == passes {
            self.scene.clips.truncate(from.clips);
            self.scene.paints.truncate(from.paints);
        }
    }

    fn record(
        &mut self,
        (from, mark, held, _): Start,
        steps: &[Step],
        place: Place,
        trace: &Trace,
    ) -> Option<Rc<Chunk>> {
        let scene = &mut *self.scene;
        let plain = scene.flat.glyphs.len() - from.glyphs + scene.flat.fills.len() - from.fills;
        let parked = plain >= LEAST;
        let (mut own, mut ordered) = (Drawn::default(), Vec::new());
        let (drawn, steps, base) = if parked {
            // Put in order once, as it stays that way.
            let mut all = steps.iter().map(Step::again).collect::<Option<Vec<_>>>()?;
            uncover(&mut all, &mut scene.flat, &mut scene.hidden);
            scene.batches.order(all.drain(..), &scene.flat, &mut own, &mut ordered);
            park(self.gpu, &mut own, &mut ordered);
            (&own, &ordered[..], Base { clips: from.clips, paints: from.paints, ..CHUNK })
        } else {
            (&scene.flat, steps, from)
        };
        let instances = &drawn.instances[base.instances..];
        let (mut pages, mut fringed) = (0, false);
        for i in instances {
            if i.params[1] == KIND_GLYPH {
                pages |= 1 << (i.params[2] as u32).min(31);
            }
        }
        let mut masked = false;
        let mut within = Vec::new();
        for s in steps {
            let page = match &s.op {
                Op::Glyphs { page, .. } => *page,
                Op::Parked(p) => match p.kind {
                    Kind::Glyphs { page } => page,
                    Kind::Fills { .. } => continue,
                },
                Op::Kept(r) => {
                    pages |= r.chunk.pages;
                    fringed |= r.chunk.lit.is_some();
                    masked |= r.chunk.masks.is_some();
                    continue;
                }
                _ => continue,
            };
            match page {
                Some(page) => pages |= 1 << page.min(31),
                None => fringed = true,
            }
        }
        if steps.iter().any(|s| matches!(s.op, Op::Kept(_))) {
            for key in self.lists.held.split_off(held) {
                if self.lists.get(key).is_some_and(|e| e.chunk.as_ref().is_some_and(|c| c.is_apart())) {
                    within.push(key);
                }
                self.lists.held.push(key);
            }
        }
        let outer = self.clip.for_rune().map(|c| {
            let mut clipped = Instance::zeroed();
            c.0.apply(&mut clipped);
            clipped
        });
        let is_outer = |i: &Instance| outer.as_ref().is_some_and(|o| o.clip == i.clip && o.fade == i.fade);
        let to = Move {
            from: base,
            to: CHUNK,
            by: [0.0; 2],
            boxes: [self.clip.rect; 2],
            nodes: [self.clip.node, AROUND],
            scissors: [None; 2],
        };
        let quads: Box<[_]> = drawn.quads[base.quads..].iter().map(|q| to.quad(q)).collect();
        masked |= quads.iter().any(|q| q.refs[0] == quad::MASK);
        Some(Rc::new(Chunk {
            place,
            cut: trace.cut,
            free: trace.free,
            around: Around::of(&self.clip),
            area: steps.iter().map(|s| s.area).reduce(union).unwrap_or_default(),
            instances: instances.iter().map(|i| (*i, is_outer(i))).collect(),
            fills: drawn.fills[base.fills..].into(),
            glyphs: to.glyphs(&drawn.glyphs[base.glyphs..], false).collect(),
            clips: self.scene.clips[from.clips..].iter().map(|c| to.clip(c)).collect(),
            paints: self.scene.paints[from.paints..].into(),
            steps: steps.iter().map(|s| to.step(s)).collect::<Option<_>>()?,
            marks: Rc::new(self.marks.since(mark)),
            clip: self.clip.key,
            pages,
            masks: masked.then_some(self.masks.generation),
            lit: fringed.then(|| self.text.fringes().generation),
            quads,
            parked,
            within: within.into(),
        }))
    }

    /// Draws what is kept. `new` is for what was drawn for this paint.
    fn replay(&mut self, key: Key, c: Rc<Chunk>, by: [f32; 2], new: bool) {
        self.lists.held.push(key);
        self.lists.touch(&c.within);
        let (clip, all) = (self.clip.rect, moved_box(c.area, by));
        if self.trace.edge == clip {
            self.add_cut([0, 1].map(|i| c.cut[i] || all[i] < clip[i] || all[i + 2] > clip[i + 2]));
        }
        self.trace.unclipped(c.free.map(|a| meeting(moved_box(a, by), clip)).filter(|a| size(*a) > 0.0));
        let turn = (by != [0.0; 2] || c.clip != self.clip.key)
            .then(|| mix(self.clip.key, u64::from(by[0].to_bits()) << 32 | u64::from(by[1].to_bits())));
        if !c.marks.all.is_empty() {
            self.marks.take(&c.marks, by, turn, clip);
        }
        let apart = c.is_apart();
        let replay = Replay { chunk: c, by, clip: self.clip, new };
        if self.is_kept() && !apart {
            // The list around it is to have a copy.
            let steps = &mut self.steps;
            replay.put(self.scene, &mut |_, s| push(steps, s));
        } else if size(meeting(all, clip)) > 0.0 {
            self.push_step(Op::Kept(replay), meeting(all, clip));
        }
    }
}

/// Commands in a list, and in those in it, that is recorded when it first shows up.
const SMALL: usize = 48;

/// Where a list begins: in the scene, the marks, the lists held and the passes.
type Start = (Base, [usize; 2], usize, usize);

/// `clip` with what is in sight if it all goes on to move as it did.
fn ahead(clip: Area, by: [f32; 2]) -> Area {
    let mut all = clip;
    for i in 0..2 {
        let far = AHEAD.max(((clip[i + 2] - clip[i]) / 2.0).floor());
        let (before, after) = if by[i] > 0.0 { (far, BEHIND) } else { (BEHIND, far) };
        if by[i] != 0.0 {
            (all[i], all[i + 2]) = (clip[i] - before, clip[i + 2] + after);
        }
    }
    all
}

impl Around {
    fn of(clip: &ClipState) -> Self {
        let rune = clip.for_rune();
        let round = rune.map(|r| r.0.radii != [0.0; 4]);
        Self { round: clip.node != 0, rune: round, scissor: rune.and_then(|r| r.1) }
    }

    /// Whether what was drawn in it can be drawn again in `clip`.
    fn serves(&self, clip: &ClipState) -> bool {
        if clip.node == 0 {
            return !self.round;
        }
        let now = Self::of(clip);
        (self.round, self.rune) == (now.round, now.rune)
    }
}

impl Chunk {
    /// Whether what is around it only refers to it.
    fn is_apart(&self) -> bool {
        self.parked || !self.within.is_empty()
    }

    /// How far to move it to `place`, if it can be. `clip` is the key of the clip there.
    fn fits(&self, place: &Place, clip: u64) -> Option<[f32; 2]> {
        if !self.within.is_empty() && !(self.place == *place && self.clip == clip) {
            return None;
        }
        let by = self.place.way(place)?;
        let (all, clip) = (moved_box(self.place.clip, by), place.clip);
        (0..2).all(|i| !self.cut[i] || (all[i] <= clip[i] && all[i + 2] >= clip[i + 2])).then_some(by)
    }
}

fn shift(at: u32, from: usize, to: usize) -> u32 {
    (at as usize + to - from) as u32
}

pub(super) fn moved_box(r: [f32; 4], [x, y]: [f32; 2]) -> [f32; 4] {
    [r[0] + x, r[1] + y, r[2] + x, r[3] + y]
}

fn shifted(r: [i16; 4], [x, y]: [i16; 2]) -> [i16; 4] {
    [r[0].wrapping_add(x), r[1].wrapping_add(y), r[2].wrapping_add(x), r[3].wrapping_add(y)]
}

impl Move {
    /// A box of whole pixels, empty where it is out of sight.
    fn pixels(&self, r: [i16; 4]) -> [i16; 4] {
        let r = meeting(moved_box(r.map(f32::from), self.by), self.boxes[1]);
        if size(r) > 0.0 { r.map(|v| v as i16) } else { [0; 4] }
    }

    fn node(&self, n: u32) -> u32 {
        if n == self.nodes[0] {
            self.nodes[1]
        } else if n == 0 {
            0
        } else {
            shift(n, self.from.clips, self.to.clips)
        }
    }

    fn quad(&self, q: &Quad) -> Quad {
        let (mut q, [x, y]) = (*q, self.by);
        q.params[0] += x;
        q.params[1] += y;
        if q.refs[0] == quad::MASK {
            q.rect = meeting(moved_box(q.rect, self.by), self.boxes[1]);
            q.uv[0] -= x;
            q.uv[1] -= y;
        }
        q.clip =
            if q.clip == self.boxes[0] { self.boxes[1] } else { meeting(moved_box(q.clip, self.by), self.boxes[1]) };
        if q.refs[1] != 0 {
            q.refs[1] = shift(q.refs[1], self.from.paints, self.to.paints);
        }
        q.refs[2] = self.node(q.refs[2]);
        q
    }

    /// Most of what is kept. `inside`: nothing of it passes the clip around the list.
    fn glyphs(&self, from: &[Glyph], inside: bool) -> impl ExactSizeIterator<Item = Glyph> {
        let ([x, y], clips) = (self.by.map(|v| v as i16), self.to.clips.wrapping_sub(self.from.clips) as u32);
        // Less room for a number here.
        let [around, now] = self.nodes.map(|n| if n == AROUND { quad::NODE } else { n });
        from.iter().map(move |g| {
            let node = match g.clip & quad::NODE {
                n if n == around => now,
                0 => 0,
                n => n.wrapping_add(clips),
            };
            let rect = if inside { shifted(g.rect, [x, y]) } else { self.pixels(g.rect) };
            Glyph { rect, uv: [g.uv[0] - x, g.uv[1] - y], clip: g.clip & !quad::NODE | node, ..*g }
        })
    }

    fn fills(&self, from: &[Fill], inside: bool) -> impl ExactSizeIterator<Item = Fill> {
        let by = self.by.map(|v| v as i16);
        from.iter().map(move |f| Fill { rect: if inside { shifted(f.rect, by) } else { self.pixels(f.rect) }, ..*f })
    }

    fn clip(&self, c: &ClipNode) -> ClipNode {
        let (mut c, [x, y]) = (*c, self.by);
        c.t[0] -= c.m[0] * x + c.m[2] * y;
        c.t[1] -= c.m[1] * x + c.m[3] * y;
        c.t[2] = self.node(c.t[2] as u32) as f32;
        c
    }

    /// `None` for what only holds for one paint.
    fn step(&self, s: &Step) -> Option<Step> {
        let (whole, clip) = (moved_box(s.area, self.by), self.boxes[1]);
        let op = match &s.op {
            Op::Rune { range, shape, scissor } => {
                let at = |v| shift(v, self.from.instances, self.to.instances);
                let scissor = match scissor {
                    s if *s == self.scissors[0] => self.scissors[1],
                    s => s.map(|s| moved_box(s, self.by)),
                };
                // A rounded clip isn't cut to the one around the list.
                let scissor =
                    if holds(&clip, &whole) { scissor } else { Some(scissor.map_or(clip, |s| meeting(s, clip))) };
                Op::Rune { range: at(range.start)..at(range.end), shape: *shape, scissor }
            }
            Op::Fills { range, opaque } => {
                let at = |v| shift(v, self.from.fills, self.to.fills);
                Op::Fills { range: at(range.start)..at(range.end), opaque: *opaque }
            }
            Op::Quads { range, bind, look } => {
                let at = |v| shift(v, self.from.quads, self.to.quads);
                Op::Quads { range: at(range.start)..at(range.end), bind: bind.clone(), look: *look }
            }
            Op::Glyphs { range, page } => {
                let at = |v| shift(v, self.from.glyphs, self.to.glyphs);
                Op::Glyphs { range: at(range.start)..at(range.end), page: *page }
            }
            Op::Parked(p) => Op::Parked(p.moved(self.by, clip)),
            Op::Kept(r) => Op::Kept(r.again()),
            Op::Shader { .. } | Op::Effect { .. } | Op::Down { .. } | Op::Shows(_) => return None,
        };
        Some(Step { op, area: meeting(whole, clip) })
    }
}
