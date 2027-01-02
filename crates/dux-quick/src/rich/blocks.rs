//! The blocks of a document, in groups that one shares with those it was made from. A change costs what its group does,
//! and so does keeping the document before it, as undoing needs.

use std::ops::{Index, Range};
use std::rc::Rc;

use smallvec::{SmallVec, smallvec};

use super::{Block, Item};

/// How many blocks a group has at most.
const MOST: usize = 128;

#[derive(Clone, Debug, Default)]
pub struct Blocks {
    /// None is empty. Each with how many blocks are before it.
    groups: SmallVec<[(usize, Rc<Group>); 1]>,
    len: usize,
}

#[derive(Clone, Debug)]
struct Group {
    blocks: Vec<Rc<Block>>,
    /// Of their texts.
    bytes: usize,
    images: usize,
    is_aligned: bool,
    has_items: bool,
}

impl Group {
    fn new(blocks: Vec<Rc<Block>>) -> Self {
        let bytes = blocks.iter().map(|b| b.text.len()).sum();
        let images = blocks.iter().map(|b| b.images.len()).sum();
        let is_aligned = blocks.iter().any(|b| b.align.is_some() || b.rule);
        let has_items = blocks.iter().any(|b| b.item.is_some());
        Self { blocks, bytes, images, is_aligned, has_items }
    }
}

impl Blocks {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub fn get(&self, at: usize) -> Option<&Rc<Block>> {
        let (first, group) = self.groups.get(self.group(at))?;
        group.blocks.get(at - first)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Rc<Block>> {
        self.groups.iter().flat_map(|(_, g)| &g.blocks)
    }

    pub fn range(&self, r: Range<usize>) -> impl Iterator<Item = &Rc<Block>> {
        let group = self.group(r.start);
        let skipped = self.groups.get(group).map_or(0, |g| r.start - g.0);
        self.groups.iter().skip(group).flat_map(|(_, g)| &g.blocks).skip(skipped).take(r.len())
    }

    /// The list items among those of a range.
    pub fn items(&self, r: Range<usize>) -> impl Iterator<Item = Item> {
        let groups = self.groups.iter().skip(self.group(r.start)).take_while(move |g| g.0 < r.end);
        groups.filter(|(_, g)| g.has_items).flat_map(move |(first, g)| {
            let end = g.blocks.len().min(r.end - first);
            g.blocks[r.start.saturating_sub(*first).min(end)..end].iter().filter_map(|b| b.item)
        })
    }

    /// The group that a block is in, or the last one.
    fn group(&self, block: usize) -> usize {
        self.groups.partition_point(|g| g.0 <= block).max(1) - 1
    }

    /// Puts others in the place of some.
    pub fn splice(&mut self, r: Range<usize>, new: impl IntoIterator<Item = Rc<Block>>) {
        let from = self.group(r.start);
        let to = if r.is_empty() { from } else { self.group(r.end - 1) };
        let to = (to + 1).min(self.groups.len());
        let mut first = self.groups.get(from).map_or(0, |g| g.0);
        let mut all: Vec<_> = self.groups[from..to].iter().flat_map(|(_, g)| &g.blocks).cloned().collect();
        let old = all.len();
        all.splice(r.start - first..r.end - first, new);
        self.len = self.len - old + all.len();
        let group = |blocks| (0, Rc::new(Group::new(blocks)));
        let groups: SmallVec<[_; 1]> = match all.len() {
            0 => SmallVec::new(),
            1..=MOST => smallvec![group(all)],
            n => {
                // Evenly, so that there is room for more in each.
                let count = n.div_ceil(MOST);
                let mut all = all.into_iter();
                (0..count).map(|_| group(all.by_ref().take(n.div_ceil(count)).collect())).collect()
            }
        };
        self.groups.drain(from..to);
        self.groups.insert_many(from, groups);
        for (at, group) in &mut self.groups[from..] {
            *at = first;
            first += group.blocks.len();
        }
    }

    /// Changes those of a range.
    pub fn change(&mut self, r: Range<usize>, f: impl FnMut(usize, &mut Block)) {
        self.change_some(r, |_| true, f);
    }

    /// Changes those of a range that `which` chooses.
    pub fn change_some(&mut self, r: Range<usize>, which: fn(&Block) -> bool, mut f: impl FnMut(usize, &mut Block)) {
        for (first, group) in &mut self.groups {
            let inside = r.start.max(*first)..r.end.min(*first + group.blocks.len());
            if inside.clone().any(|i| which(&group.blocks[i - *first])) {
                let mut blocks = group.blocks.clone();
                for i in inside.filter(|i| which(&group.blocks[i - *first])) {
                    f(i, Rc::make_mut(&mut blocks[i - *first]));
                }
                *group = Rc::new(Group::new(blocks));
            }
        }
    }

    pub fn into_blocks(self) -> Vec<Block> {
        let group = |(_, g)| Rc::try_unwrap(g).map_or_else(|g: Rc<Group>| g.blocks.clone(), |g| g.blocks);
        self.groups.into_iter().flat_map(group).map(Rc::unwrap_or_clone).collect()
    }

    /// Of all their texts.
    pub fn bytes(&self) -> usize {
        self.groups.iter().map(|(_, g)| g.bytes).sum()
    }

    /// The block at a byte of the text, where each ends with a break of one byte, and where in the text it starts.
    pub fn at_byte(&self, at: usize) -> (usize, usize) {
        let (mut block, mut start) = (0, 0);
        let mut groups = self.groups.iter().peekable();
        while let Some((_, g)) = groups.next_if(|(_, g)| start + g.bytes + g.blocks.len() <= at) {
            (block, start) = (block + g.blocks.len(), start + g.bytes + g.blocks.len());
        }
        let Some((_, group)) = groups.next() else {
            let last = self[block - 1].text.len() + 1;
            return (block - 1, start - last);
        };
        for b in &group.blocks {
            if start + b.text.len() >= at {
                break;
            }
            (block, start) = (block + 1, start + b.text.len() + 1);
        }
        (block, start)
    }

    pub fn has_images(&self) -> bool {
        self.groups.iter().any(|(_, g)| g.images > 0)
    }

    /// How many pictures there are before a block.
    pub fn images_before(&self, block: usize) -> usize {
        let here = self.groups.partition_point(|(first, g)| first + g.blocks.len() <= block);
        let inside = self.groups.get(here).map_or(&[][..], |(first, g)| &g.blocks[..block - first]);
        let groups: usize = self.groups[..here].iter().map(|(_, g)| g.images).sum();
        groups + inside.iter().map(|b| b.images.len()).sum::<usize>()
    }

    /// Whether where one goes hangs on the width there is.
    pub fn is_aligned(&self) -> bool {
        self.groups.iter().any(|(_, g)| g.is_aligned)
    }

    /// How many are the same in both at the start, and how many of the rest are at the end. Only looks at what they
    /// don't share.
    pub fn common(&self, other: &Self) -> [usize; 2] {
        let shared = |(a, b): &(&(usize, Rc<Group>), &(usize, Rc<Group>))| Rc::ptr_eq(&a.1, &b.1);
        // Blocks with pictures are made anew when one arrives.
        let same = |(a, b): &(&Rc<Block>, &Rc<Block>)| Rc::ptr_eq(a, b) || !a.images.is_empty() && a == b;
        let count = |groups: usize| self.groups.get(groups).map_or(self.len, |g| g.0);
        let n = self.groups.iter().zip(&other.groups).take_while(shared).count();
        let rest = |of: &Self| of.groups.len() - n;
        let head = self.blocks_of(n..).zip(other.blocks_of(n..)).take_while(same).count() + count(n);
        let n = self.groups.iter().rev().zip(other.groups.iter().rev()).take_while(shared).count();
        let n = n.min(rest(self)).min(rest(other));
        let end = |of: &Self| of.groups.len() - n;
        let (a, b) = (self.blocks_of(..end(self)).rev(), other.blocks_of(..end(other)).rev());
        let (most, shared) = (self.len.min(other.len) - head, self.len - count(end(self)));
        let more = a.zip(b).take(most.saturating_sub(shared)).take_while(same).count();
        [head, most.min(shared + more)]
    }

    fn blocks_of<R>(&self, groups: R) -> impl DoubleEndedIterator<Item = &Rc<Block>>
    where
        R: std::slice::SliceIndex<[(usize, Rc<Group>)], Output = [(usize, Rc<Group>)]>,
    {
        self.groups[groups].iter().flat_map(|(_, g)| &g.blocks)
    }
}

impl Index<usize> for Blocks {
    type Output = Rc<Block>;

    fn index(&self, at: usize) -> &Rc<Block> {
        let (first, group) = &self.groups[self.group(at)];
        &group.blocks[at - first]
    }
}

impl FromIterator<Block> for Blocks {
    fn from_iter<T: IntoIterator<Item = Block>>(blocks: T) -> Self {
        let blocks: Vec<_> = blocks.into_iter().map(Rc::new).collect();
        if (1..=MOST).contains(&blocks.len()) {
            return Self { len: blocks.len(), groups: smallvec![(0, Rc::new(Group::new(blocks)))] };
        }
        let mut all = Self::default();
        all.splice(0..0, blocks);
        all
    }
}

impl PartialEq for Blocks {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().zip(other.iter()).all(|(a, b)| Rc::ptr_eq(a, b) || a == b)
    }
}
