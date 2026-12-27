//! What differs between two paints of a target, to draw only that.
//!
//! Each draw leaves a mark: a hash of all that reaches the GPU for it, and the pixels it may touch. Lists have marks
//! around those of what is in them, so that one that stays is one comparison. What has the same mark in both paints,
//! in the same order, looks the same; the damage is where the others are and were.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::rc::Rc;

use dux_scene::Color;
use smallvec::SmallVec;

use super::batch::{Area, shrink, size, union};
use super::cover::{holds, meeting};
use super::lists::moved_box;
use crate::text::FxMap;

/// The most boxes of a damage. Each costs a pass over the draws in it.
pub(super) const BOXES: usize = 4;
/// Pixels a box may take in that didn't change, for one box less.
const SLACK: f32 = 2048.0;
/// Paints to remember, more than a window has images.
const PAST: usize = 8;

/// Mixes two words into one. From wyhash, which is in the public domain.
pub(super) fn mix(a: u64, b: u64) -> u64 {
    let wide = u128::from(a ^ 0xa076_1d64_78bd_642f) * u128::from(b ^ 0xe703_7ed1_a0b4_28db);
    wide as u64 ^ (wide >> 64) as u64
}

pub(super) fn hash(seed: u64, data: &[u8]) -> u64 {
    let word = |b: &[u8; 8]| u64::from_le_bytes(*b);
    let (pairs, rest) = data.as_chunks::<16>();
    let mut h = mix(seed, data.len() as u64);
    for p in pairs {
        let (halves, _) = p.as_chunks::<8>();
        h = mix(h ^ word(&halves[0]), word(&halves[1]));
    }
    if !rest.is_empty() {
        let mut last = [0; 16];
        last[..rest.len()].copy_from_slice(rest);
        let (halves, _) = last.as_chunks::<8>();
        h = mix(h ^ word(&halves[0]), word(&halves[1]));
    }
    h
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Mark {
    /// Equal for what looks the same.
    pub key: u64,
    pub area: Area,
    /// How many marks after it are of what is in it.
    pub inner: u32,
    /// Where else those are, as the place in [`Marks::far`] and 1. 0 for nowhere.
    pub far: u32,
}

impl Mark {
    /// The same somewhere else, cut to `clip`. `turn` tells the places apart, where they differ.
    fn moved(&self, by: [f32; 2], turn: Option<u64>, clip: Area) -> Self {
        let key = turn.map_or(self.key, |t| mix(self.key, t));
        Self { key, area: meeting(moved_box(self.area, by), clip), ..*self }
    }
}

/// What was drawn, in order.
#[derive(Clone, Default)]
pub(crate) struct Marks {
    pub all: Vec<Mark>,
    /// The marks of lists that are kept, for when it matters what is in them.
    far: Vec<Far>,
}

/// The marks of a kept list where it is now.
#[derive(Clone)]
struct Far {
    of: Rc<Marks>,
    by: [f32; 2],
    turn: Option<u64>,
    clip: Area,
}

impl Far {
    /// The same with a list around it that is somewhere else, as [`Mark::moved`].
    fn moved(&self, by: [f32; 2], turn: Option<u64>, clip: Area) -> Self {
        let turn = match (self.turn, turn) {
            (Some(a), Some(b)) => Some(mix(a, b)),
            (a, b) => a.or(b),
        };
        let clip = meeting(moved_box(self.clip, by), clip);
        Self { of: self.of.clone(), by: [self.by[0] + by[0], self.by[1] + by[1]], turn, clip }
    }
}

/// With more marks a list keeps them for itself.
const FEW: usize = 2;

impl Marks {
    pub fn clear(&mut self) {
        self.all.clear();
        self.far.clear();
    }

    pub fn release(&mut self) {
        shrink(&mut self.all);
        shrink(&mut self.far);
    }

    /// How much there is, to go back to.
    pub fn len(&self) -> [usize; 2] {
        [self.all.len(), self.far.len()]
    }

    pub fn truncate(&mut self, [all, far]: [usize; 2]) {
        self.all.truncate(all);
        self.far.truncate(far);
    }

    /// A hash of all that they stand for.
    pub fn content(&self) -> u64 {
        content(&self.all)
    }

    /// Those from `from` on.
    pub fn since(&self, [all, far]: [usize; 2]) -> Self {
        let near = |m: &Mark| Mark { far: m.far.saturating_sub(far as u32), ..*m };
        Self { all: self.all[all..].iter().map(near).collect(), far: self.far[far..].into() }
    }

    /// Adds those of a kept list, the first of which is its own.
    pub fn take(&mut self, of: &Rc<Self>, by: [f32; 2], turn: Option<u64>, clip: Area) {
        let far = self.far.len() as u32;
        if of.all.len() <= FEW {
            let near = |m: &Mark| Mark { far: if m.far == 0 { 0 } else { m.far + far }, ..m.moved(by, turn, clip) };
            self.all.extend(of.all.iter().map(near));
            self.far.extend(of.far.iter().map(|f| f.moved(by, turn, clip)));
        } else {
            self.far.push(Far { of: of.clone(), by, turn, clip });
            self.all.push(Mark { inner: 0, far: far + 1, ..of.all[0].moved(by, turn, clip) });
        }
    }

    fn side(&self) -> Side<'_> {
        Side { marks: Cow::Borrowed(&self.all), far: Cow::Borrowed(&self.far) }
    }
}

pub(super) fn content(marks: &[Mark]) -> u64 {
    let (mut h, mut i) = (1, 0);
    while let Some(m) = marks.get(i) {
        h = mix(h, m.key);
        h = m.area.as_chunks::<2>().0.iter().fold(h, |h, [a, b]| mix(h ^ u64::from(a.to_bits()), b.to_bits().into()));
        i += 1 + m.inner as usize;
    }
    h
}

/// Some marks, and where those that aren't among them are.
struct Side<'a> {
    marks: Cow<'a, [Mark]>,
    far: Cow<'a, [Far]>,
}

impl<'a> Side<'a> {
    /// What is in the first of `marks`.
    fn within(marks: &'a [Mark], far: &'a [Far]) -> Option<Self> {
        if marks.len() > 1 {
            return Some(Self { marks: Cow::Borrowed(&marks[1..]), far: Cow::Borrowed(far) });
        }
        let f = far.get((marks[0].far as usize).checked_sub(1)?)?;
        let marks = f.of.all[1..].iter().map(|m| m.moved(f.by, f.turn, f.clip)).collect();
        Some(Self { marks: Cow::Owned(marks), far: f.of.far.iter().map(|g| g.moved(f.by, f.turn, f.clip)).collect() })
    }
}

/// A few boxes, in whole pixels: left, top, right, bottom. They may overlap.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Region(Vec<Area>);

impl Region {
    pub fn whole((w, h): (u32, u32)) -> Self {
        Self(vec![[0.0, 0.0, w as f32, h as f32]])
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn boxes(&self) -> &[Area] {
        &self.0
    }

    pub fn meets(&self, a: &Area) -> bool {
        self.0.iter().any(|b| size(meeting(*a, *b)) > 0.0)
    }

    fn holds(&self, a: &Area) -> bool {
        size(*a) <= 0.0 || self.0.iter().any(|b| holds(b, a))
    }

    pub fn covers(&self, (w, h): (u32, u32)) -> bool {
        self.0.iter().any(|b| holds(b, &[0.0, 0.0, w as f32, h as f32]))
    }

    pub fn add(&mut self, mut a: Area) {
        if size(a) <= 0.0 {
            return;
        }
        // What two boxes take in on top when they become one.
        let more = |a: Area, b: Area| size(union(a, b)) - size(a) - size(b) + size(meeting(a, b));
        while let Some(i) = self.0.iter().position(|b| more(a, *b) <= SLACK) {
            a = union(a, self.0.swap_remove(i));
        }
        self.0.push(a);
        if self.0.len() > BOXES {
            let pairs = (0..self.0.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
            let cost = |(i, j): &(usize, usize)| more(self.0[*i], self.0[*j]);
            if let Some((i, j)) = pairs.min_by(|p, q| cost(p).total_cmp(&cost(q))) {
                let (b, a) = (self.0.swap_remove(i), self.0.swap_remove(j));
                self.add(union(a, b));
            }
        }
    }

    pub fn join(&mut self, other: &Self) {
        other.0.iter().for_each(|b| self.add(*b));
    }

    /// Cuts it to a target, and makes one box of it where that is most of the target.
    pub fn fit(mut self, (w, h): (u32, u32)) -> Self {
        let whole = [0.0, 0.0, w as f32, h as f32];
        self.0 = self.0.iter().map(|b| meeting(*b, whole)).filter(|b| size(*b) > 0.0).collect();
        if self.0.iter().map(|b| size(*b)).sum::<f32>() > 0.8 * size(whole) { Self(vec![whole]) } else { self }
    }
}

/// The marks next to each other in `marks`, without those in them.
fn beside(marks: &[Mark]) -> SmallVec<[&[Mark]; 4]> {
    let each = || {
        let mut left = marks;
        std::iter::from_fn(move || {
            let (one, rest) = left.split_at(1 + left.first()?.inner as usize);
            left = rest;
            Some(one)
        })
    };
    // Counted first, as growing takes longer.
    let mut out = SmallVec::with_capacity(each().count());
    out.extend(each());
    out
}

fn same(a: &[Mark], b: &[Mark]) -> bool {
    a[0].key == b[0].key && a[0].area == b[0].area
}

fn compare(old: &Side<'_>, new: &Side<'_>, out: &mut Region) {
    let far = [&*old.far, &*new.far];
    let (old, new) = (beside(&old.marks), beside(&new.marks));
    let ahead = old.iter().zip(&new).take_while(|(a, b)| same(a, b)).count();
    let (old, new) = (&old[ahead..], &new[ahead..]);
    let behind = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| same(a, b)).count();
    let (old, new) = (&old[..old.len() - behind], &new[..new.len() - behind]);
    if old.is_empty() || new.is_empty() || (old.len() == 1 && new.len() == 1) {
        return unlike(old, new, far, out);
    }
    // The first of each that stays, for as long as they come in the same order.
    let mut first = First::new(old, new.len());
    let (mut from, mut to) = (0, 0);
    for (j, b) in new.iter().enumerate() {
        if let Some(i) = first.of(b[0].key, from)
            && same(old[i], b)
        {
            unlike(&old[from..i], &new[to..j], far, out);
            (from, to) = (i + 1, j + 1);
        }
    }
    unlike(&old[from..], &new[to..], far, out);
}

/// Finds marks by their key.
enum First<'a> {
    /// So few that looking through them is less than a map.
    Few(&'a [&'a [Mark]]),
    /// The place of the first of each, and for every place the next with the same key.
    Many(FxMap<u64, usize>, Vec<usize>),
}

impl<'a> First<'a> {
    fn new(marks: &'a [&'a [Mark]], times: usize) -> Self {
        if marks.len() * times <= 1024 {
            return Self::Few(marks);
        }
        let mut places = FxMap::with_capacity_and_hasher(marks.len(), Default::default());
        let mut next = vec![usize::MAX; marks.len()];
        for (i, m) in marks.iter().enumerate().rev() {
            next[i] = places.insert(m[0].key, i).unwrap_or(usize::MAX);
        }
        Self::Many(places, next)
    }

    /// The first one with `key` from `from` on, which never gets less.
    fn of(&mut self, key: u64, from: usize) -> Option<usize> {
        match self {
            Self::Few(marks) => marks[from..].iter().position(|m| m[0].key == key).map(|i| from + i),
            Self::Many(places, next) => {
                let at = places.get_mut(&key)?;
                while *at < from {
                    *at = next[*at];
                }
                (*at != usize::MAX).then_some(*at)
            }
        }
    }
}

/// Two runs of which nothing is known to stay. Lists in both are taken for the same, changed.
fn unlike(old: &[&[Mark]], new: &[&[Mark]], far: [&[Far]; 2], out: &mut Region) {
    for i in 0..old.len().max(new.len()) {
        let (a, b) = (old.get(i), new.get(i));
        // Nothing in them can add to it.
        if [a, b].into_iter().flatten().all(|m| out.holds(&m[0].area)) {
            continue;
        }
        if let (Some(a), Some(b)) = (a, b)
            && !is_moved(a, b, far)
            && !is_shifted(&a[0].area, &b[0].area)
            && let (Some(a), Some(b)) = (Side::within(a, far[0]), Side::within(b, far[1]))
        {
            compare(&a, &b, out);
        } else {
            a.into_iter().chain(b).for_each(|m| out.add(m[0].area));
        }
    }
}

/// Whether something of the same size is elsewhere: what is in it is too, more likely than not.
fn is_shifted(a: &Area, b: &Area) -> bool {
    (a[0], a[1]) != (b[0], b[1]) && (a[2] - a[0], a[3] - a[1]) == (b[2] - b[0], b[3] - b[1])
}

/// Whether both are the same kept list, which then is all somewhere else.
fn is_moved(a: &[Mark], b: &[Mark], far: [&[Far]; 2]) -> bool {
    let of = |m: &[Mark], far: &[Far]| (m[0].far as usize).checked_sub(1).map(|i| Rc::as_ptr(&far[i].of));
    of(a, far[0]).is_some_and(|a| Some(a) == of(b, far[1]))
}

/// What a texture holds, by its marks.
#[derive(Default)]
pub(crate) struct Held {
    marks: Marks,
}

impl Held {
    /// Takes over what is drawn now. Gives what of it is new.
    pub fn update(&mut self, marks: &mut Marks) -> Region {
        let mut out = Region::default();
        compare(&self.marks.side(), &marks.side(), &mut out);
        std::mem::swap(&mut self.marks, marks);
        out
    }
}

/// What the images of a window hold.
#[derive(Default)]
pub(crate) struct Kept {
    held: Held,
    /// What the marks don't tell of: the target's size and its colour.
    like: Option<((u32, u32), Color)>,
    /// What each paint changed, the latest first.
    past: VecDeque<Region>,
    /// How many there were.
    paints: u64,
    /// The paint each image of the window was drawn for.
    images: Vec<Option<u64>>,
    /// The latest that was shown.
    shown: Option<u64>,
}

impl Kept {
    pub fn update(&mut self, marks: &mut Marks, size: (u32, u32), clear: Color) {
        let changes = self.held.update(marks);
        let known = self.like.replace((size, clear)) == Some((size, clear));
        let changes = if known { changes.fit(size) } else { Region::whole(size) };
        if changes.is_empty() {
            return;
        }
        self.past.push_front(changes);
        self.past.truncate(PAST);
        self.paints += 1;
    }

    fn since(&self, paint: Option<u64>) -> Option<Region> {
        let n = usize::try_from(self.paints - paint?).ok().filter(|n| *n <= self.past.len())?;
        let mut all = Region::default();
        self.past.iter().take(n).for_each(|r| all.join(r));
        Some(all.fit(self.like?.0))
    }

    /// Whether the latest paint looks like what is shown.
    pub fn is_shown(&self) -> bool {
        self.shown == Some(self.paints)
    }

    /// What to draw into an image for it to look like the latest paint. It comes as its number and whether it holds
    /// what was drawn into it.
    pub fn draw(&mut self, image: Option<(usize, bool)>) -> Region {
        let whole = Region::whole(self.like.map_or((0, 0), |l| l.0));
        let Some((i, holds)) = image else { return whole };
        if self.images.len() <= i {
            self.images.resize(i + 1, None);
        }
        let before = self.images[i].replace(self.paints);
        self.since(before.filter(|_| holds)).unwrap_or(whole)
    }

    /// Notes that an image with the latest paint goes to the screen. Gives where it differs from the one before.
    pub fn show(&mut self) -> Region {
        let before = self.shown.replace(self.paints);
        self.since(before).unwrap_or_else(|| Region::whole(self.like.map_or((0, 0), |l| l.0)))
    }

    /// The images are gone, or hold anything.
    pub fn forget_images(&mut self) {
        self.images.clear();
        self.shown = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(key: u64, x: f32) -> Mark {
        Mark { key, area: [x, 0.0, x + 100.0, 100.0], inner: 0, far: 0 }
    }

    fn within(key: u64, marks: &[Mark]) -> Vec<Mark> {
        let area = marks.iter().map(|m| m.area).reduce(union).unwrap();
        let mut all = vec![Mark { key, area, inner: marks.len() as u32, far: 0 }];
        all.extend(marks);
        all
    }

    fn damage(old: &[Mark], new: &[Mark]) -> Vec<Area> {
        let mut out = Region::default();
        let side = |m: &[Mark]| Marks { all: m.into(), far: Vec::new() };
        compare(&side(old).side(), &side(new).side(), &mut out);
        out.0
    }

    #[test]
    fn many_kept_lists_are_given_back() {
        let mut marks = Marks { all: Vec::new(), far: Vec::with_capacity(10_000) };
        marks.release();
        assert_eq!(marks.far.capacity(), 0);
    }

    #[test]
    fn only_what_changed_is_damaged() {
        let at = |x: f32| leaf(1, x).area;
        let old = [leaf(1, 0.0), leaf(2, 200.0), leaf(3, 400.0), leaf(4, 600.0)];
        assert!(damage(&old, &old).is_empty());
        assert_eq!(damage(&old, &[old[0], old[1], leaf(9, 400.0), old[3]]), [at(400.0)]);
        assert_eq!(damage(&old, &[old[0], old[2], old[3]]), [at(200.0)]);
        assert_eq!(damage(&old, &[old[0], old[1], old[2], leaf(8, 800.0), old[3]]), [at(800.0)]);
        // Two that change places: one of them stays, whatever lies over it.
        assert_eq!(damage(&old, &[old[0], old[2], old[1], old[3]]).len(), 1);
        // The same, elsewhere.
        assert_eq!(damage(&old, &[leaf(1, 1000.0), old[1], old[2], old[3]]).len(), 2);
    }

    #[test]
    fn many_are_compared_as_few_are() {
        // Marks with a key of two others, some gone, some new, and one that moved.
        let old: Vec<_> = (0..90).map(|i| leaf(i / 3, i as f32 * 200.0)).collect();
        let mut new: Vec<_> = old.iter().filter(|m| m.area[0] % 1400.0 != 0.0).copied().collect();
        new.insert(40, leaf(500, 77.0));
        new[60].area[0] += 1.0;
        let found = |mut first: First| {
            let mut from = 0;
            let take = |m: &Mark| first.of(m.key, from).inspect(|i| from = i + 1);
            new.iter().map(take).collect::<Vec<_>>()
        };
        let old: Vec<_> = old.iter().map(std::slice::from_ref).collect();
        let few = found(First::new(&old, 1));
        assert!(matches!(First::new(&old, 90), First::Many(..)) && few.contains(&None));
        assert_eq!(few, found(First::new(&old, 90)));
    }

    #[test]
    fn lists_in_a_list_that_moved_are_where_it_is() {
        let list = |of: Vec<Mark>| Rc::new(Marks { all: of, far: Vec::new() });
        let around = |of: &Rc<Marks>, key: u64| {
            let mut marks = Marks { all: vec![Mark { key, area: of.all[0].area, inner: 1, far: 0 }], far: Vec::new() };
            marks.take(of, [0.0, 200.0], None, [0.0, 0.0, 900.0, 900.0]);
            marks.all[0].area = marks.all[1].area;
            Rc::new(marks)
        };
        let small = around(&list(within(1, &[leaf(2, 0.0), leaf(3, 0.0)])), 4);
        let tall = Mark { area: [0.0, 0.0, 100.0, 150.0], ..leaf(5, 0.0) };
        let large = around(&list(within(6, &[leaf(2, 0.0), tall])), 7);
        let frame = |of: &Rc<Marks>, y: f32| {
            let mut marks = Marks::default();
            marks.all.push(leaf(8, 700.0));
            marks.take(of, [0.0, y], None, [0.0, 0.0, 900.0, 900.0]);
            marks
        };
        let mut held = Held::default();
        held.update(&mut frame(&small, 300.0));
        let changed = held.update(&mut frame(&large, -100.0));
        for place in [[0.0, 500.0, 100.0, 600.0], [0.0, 100.0, 100.0, 250.0]] {
            assert!(changed.holds(&place), "{place:?} in {changed:?}");
        }
    }

    #[test]
    fn lists_are_looked_into_only_if_they_differ() {
        let (a, b) = (within(7, &[leaf(1, 0.0), leaf(2, 200.0)]), within(8, &[leaf(1, 0.0), leaf(3, 200.0)]));
        assert_eq!(damage(&a, &b), [leaf(1, 200.0).area]);
        assert!(damage(&within(7, &a), &within(7, &a)).is_empty());
        assert_eq!(damage(&within(1, &a), &within(2, &b)), [leaf(1, 200.0).area]);
        assert_ne!(content(&a[1..]), content(&b[1..]));
    }

    #[test]
    fn an_image_gets_what_it_missed() {
        let mut k = Kept::default();
        let size = (2000, 100);
        let paint = |k: &mut Kept, x: f32| {
            k.update(&mut Marks { all: vec![leaf(1, 0.0), leaf(2, x)], far: Vec::new() }, size, Color::BLACK)
        };
        let whole = Region::whole(size);
        paint(&mut k, 200.0);
        assert_eq!((k.draw(Some((0, false))), k.show()), (whole.clone(), whole.clone()));
        (0..20).for_each(|_| paint(&mut k, 200.0));
        assert!(k.is_shown());
        paint(&mut k, 400.0);
        assert!(!k.is_shown());
        assert_eq!((k.draw(Some((1, true))), k.show().boxes().len()), (whole.clone(), 2));
        paint(&mut k, 600.0);
        // It holds the first paint: the box was at 200 and at 400 since.
        let r = k.draw(Some((0, true)));
        assert!(r.meets(&leaf(0, 200.0).area) && r.meets(&leaf(0, 600.0).area) && !r.meets(&leaf(0, 0.0).area));
        assert!(k.draw(Some((0, true))).is_empty());
        assert_eq!((k.draw(None), k.draw(Some((0, false)))), (whole.clone(), whole.clone()));
        k.forget_images();
        assert_eq!(k.draw(Some((0, true))), whole);
    }

    #[test]
    fn a_region_stays_small() {
        let mut r = Region::default();
        (0..50).for_each(|i| r.add([i as f32 * 300.0, 0.0, i as f32 * 300.0 + 100.0, 100.0]));
        assert!(r.0.len() <= BOXES && r.meets(&[0.0, 0.0, 1.0, 1.0]) && r.meets(&[14_799.0, 0.0, 14_800.0, 1.0]));
        assert!(r.fit((14_800, 100)).0.len() == 1);
    }
}
