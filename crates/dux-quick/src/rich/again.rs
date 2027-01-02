//! The layout of a document that differs in a part from the one laid out before: what is above the first change stays,
//! and what is below the last one only moves, all at once when nothing above it says otherwise.

use std::ops::Range;
use std::rc::Rc;

use dux_scene::{Rect, Size, TextEngine, TextLayout};

use super::place::{At, Known, Page, Placer, Setting};
use super::{Block, Document, Table};

/// How a document was laid out.
#[derive(Clone)]
pub struct Done {
    doc: Rc<Document>,
    /// What it was laid out in.
    width: Option<f64>,
    /// Before each paragraph and table that is in no other table, and at the end.
    stops: Vec<Stop>,
    /// How many items each list has.
    items: Vec<usize>,
    /// The pictures by their place in the document.
    pub pictures: Vec<(usize, Rect)>,
}

/// What there is of a layout above a block.
#[derive(Clone, Default)]
pub struct Stop {
    pub block: usize,
    pub marks: usize,
    pub shapes: usize,
    /// Those that are in no other.
    pub tables: usize,
    images: usize,
    pictures: usize,
    at: At,
    size: f64,
    natural: f64,
    /// The table that is next, unless what it shows also goes by what is above it.
    table: Option<Rc<Page>>,
}

/// Where the two layouts go on alike: the stop there in the old one, and in the new one.
pub type Joint = [Stop; 2];

impl Stop {
    fn counts(&mut self) -> [&mut usize; 6] {
        [&mut self.block, &mut self.marks, &mut self.shapes, &mut self.tables, &mut self.images, &mut self.pictures]
    }

    pub fn y(&self) -> f64 {
        self.at.y
    }
}

impl Done {
    pub fn is_of(&self, doc: &Rc<Document>) -> bool {
        Rc::ptr_eq(&self.doc, doc)
    }
}

impl Document {
    /// How many blocks two documents have in common at the start, with the tables among them, and how many at the end.
    fn common(&self, other: &Self) -> [usize; 2] {
        let [head, tail] = self.blocks.common(&other.blocks);
        let same = self.tables.iter().zip(&other.tables).take_while(|(a, b)| Rc::ptr_eq(a, b)).count();
        let table = |d: &Self| d.tables.get(same).map_or(head, |t| t.blocks.start);
        [head.min(table(self)).min(table(other)), tail]
    }

    /// Whether the table at a block is that of another document, `by` blocks further down there.
    fn has_table_of(&self, other: &Self, block: usize, by: [usize; 2]) -> bool {
        let here = |d: &Self, at| d.table_at(at, 0).map(|t| (t, d.tables[t].blocks.end));
        let (Some((a, a_end)), Some((b, b_end))) = (here(self, block), here(other, block + by[1] - by[0])) else {
            return false;
        };
        let (a, b) = (&self.tables[a..], &other.tables[b..]);
        let inside = |all: &[Rc<Table>], end| all.iter().take_while(|t| t.blocks.end <= end).count();
        are_moved(&a[..inside(a, a_end)], &b[..inside(b, b_end)], by)
    }

    /// Whether all tables from a block on are those of another document, `by` blocks further down there.
    fn has_tables_of(&self, other: &Self, block: usize, by: [usize; 2]) -> bool {
        let below = |d: &Self, at| d.tables.partition_point(|t| t.blocks.start < at);
        let (a, b) = (below(self, block), below(other, block + by[1] - by[0]));
        are_moved(&self.tables[a..], &other.tables[b..], by)
    }
}

/// Puts some in the place of others.
pub fn replace<T>(all: &mut Vec<T>, r: Range<usize>, new: Vec<T>) {
    if r == (0..all.len()) {
        *all = new;
    } else if !r.is_empty() || !new.is_empty() {
        all.splice(r, new);
    }
}

fn are_moved(a: &[Rc<Table>], b: &[Rc<Table>], by: [usize; 2]) -> bool {
    let is_moved = |(a, b): (&Rc<Table>, &Rc<Table>)| {
        if by[0] == by[1] && Rc::ptr_eq(a, b) {
            return true;
        }
        let mut a = (**a).clone();
        a.shift(|at| at + by[1] - by[0]);
        a == **b
    };
    a.len() == b.len() && a.iter().zip(b).all(is_moved)
}

/// The same as [`super::place`], given how the document before it was laid out with this setting. `row` has the layouts
/// of its blocks that are in no table. The page only has what is between the stop and the joint, or the end without one,
/// and the measures of the whole.
pub fn place_again(
    doc: &Rc<Document>,
    t: &dyn TextEngine,
    s: &Setting<'_>,
    before: Option<Done>,
    row: impl Fn(usize) -> Option<Rc<dyn TextLayout>>,
) -> (Page, Done, Stop, Option<Joint>) {
    let mut p = Placer::new(doc, t, s);
    let all = 0..doc.blocks.len();
    let nothing =
        || Done { doc: Rc::default(), width: None, stops: Vec::new(), items: Vec::new(), pictures: Vec::new() };
    let mut done = before.unwrap_or_else(nothing);
    let [mut head, mut tail] = done.doc.common(doc);
    // An item that is the same can have another number in a list that isn't.
    if let Some(list) = done.doc.lists.iter().zip(&doc.lists).position(|(a, b)| a != b) {
        let items = doc.blocks.range(0..head).position(|b| b.item.is_some_and(|i| i.list >= list));
        head = items.unwrap_or(head);
    }
    // An empty paragraph goes by what is after it, so the last one that is the same is placed again.
    let mut first = done.stops.partition_point(|s| s.block < head).saturating_sub(1);
    let mut stop = done.stops.get(first).cloned().unwrap_or_default();
    let mut width = s.width;
    if p.goes_by_widest() {
        let mut page = Page { natural_width: stop.natural, ..Page::default() };
        p.count(stop.block..all.end, 0, &mut vec![0; doc.lists.len()]);
        let (mut i, mut at) = (stop.block, stop.at);
        while i < all.end {
            i = p.step(&mut page, &mut at, i, &all, 0, None, Known::Nothing);
        }
        width = Some(page.natural_width);
    }
    if width != done.width {
        ([head, tail], first, stop) = ([0; 2], 0, Stop::default());
    }
    let old = std::mem::replace(&mut done.doc, doc.clone());
    done.width = width;
    // Items are numbered from those above on.
    done.items.resize(done.items.len().max(doc.lists.len()), 0);
    let all_items = done.items.clone();
    old.blocks.items(stop.block..old.blocks.len()).for_each(|i| done.items[i.list] -= 1);
    // The same down to a stop of the old layout.
    let (mut old_items, mut counted) = (done.items.clone(), stop.block);
    // Until something below isn't as it was.
    let mut may_join = old.lists.iter().zip(&doc.lists).all(|(a, b)| a == b);
    let mut joint = None;

    let mut page = Page { natural_width: stop.natural, size: Size::new(stop.size, 0.0), ..Page::default() };
    page.parts.reserve(all.end - tail - stop.block);
    let is_new = head + tail == 0;
    let mut stops = if is_new { std::mem::take(&mut done.stops) } else { Vec::new() };
    if is_new {
        stops.clear();
    }
    stops.reserve(all.end - tail - stop.block + 1);
    let mut old_stops = first..done.stops.len();
    let (mut at, mut i, mut marks, mut images) = (stop.at, stop.block, stop.marks, stop.images);
    loop {
        let mut here = Stop {
            block: i,
            marks,
            shapes: stop.shapes + page.shapes.len(),
            tables: stop.tables + page.tables.len(),
            images,
            pictures: stop.pictures + page.pictures.len(),
            at,
            size: page.size.w,
            natural: page.natural_width,
            table: None,
        };
        if i >= all.end {
            stops.push(here);
            break;
        }
        let mut known = Known::Nothing;
        let table = doc.table_at(i, 0);
        let next = table.map_or(i + 1, |t| doc.tables[t].blocks.end);
        if i >= all.end - tail || next <= head {
            let was = if i < head { i } else { i + old.blocks.len() - all.end };
            old_stops.start += old_stops.clone().take_while(|s| done.stops[*s].block < was).count();
            let was = done.stops[old_stops.clone()].first().filter(|s| s.block == was);
            if let Some(s) = was.filter(|s| may_join && i >= all.end - tail && i > 0 && s.block > 0) {
                old.blocks.items(counted..s.block).for_each(|i| old_items[i.list] += 1);
                counted = s.block;
                // What is widest in all of it is known when nothing above got narrower.
                if (s.at.below, s.at.after_table) == (at.below, at.after_table)
                    && s.size <= here.size
                    && s.natural <= here.natural
                    && old_items == done.items
                {
                    may_join = doc.has_tables_of(&old, i, [i, s.block]);
                    if may_join {
                        joint = Some([Stop { table: None, ..s.clone() }, here]);
                        break;
                    }
                }
            }
            known = match (was, table) {
                (Some(s), Some(_)) => match &s.table {
                    Some(page) if doc.has_table_of(&old, i, [i, s.block]) => Known::Table(page.clone()),
                    _ => Known::Nothing,
                },
                (Some(s), None) => row(s.block).map_or(Known::Nothing, Known::Paragraph),
                (None, _) => Known::Nothing,
            };
        }
        images = p.count(i..next, images, &mut done.items);
        let parts = page.parts.len();
        if let Some(t) = table {
            let inner = match known {
                Known::Table(page) => page,
                _ => Rc::new(p.table_in(t, width)),
            };
            let goes_by_above = |b: &Rc<Block>| b.item.is_some() || !b.images.is_empty();
            here.table = (!doc.blocks.range(i..next).any(goes_by_above)).then(|| inner.clone());
            known = Known::Table(inner);
        }
        stops.push(here);
        p.step(&mut page, &mut at, i, &all, 0, width, known);
        marks += page.parts[parts..].iter().filter(|p| p.block.is_none()).count();
        i = next;
    }
    let (new, mut kept) = (first + stops.len(), done.pictures.len());
    replace(&mut done.stops, first..if joint.is_some() { old_stops.start } else { old_stops.end }, stops);
    if let Some([was, here]) = &mut joint {
        done.items = all_items;
        kept = was.pictures;
        let (by, here_counts) = (here.at.y - was.at.y, here.counts().map(|n| *n));
        let was_counts = was.counts().map(|n| *n);
        let has_moved = by != 0.0 || here_counts != was_counts;
        if has_moved || here.size > was.size || here.natural > was.natural {
            for s in &mut done.stops[new..] {
                for ((n, was), here) in s.counts().into_iter().zip(was_counts).zip(here_counts) {
                    *n = *n - was + here;
                }
                s.at.y += by;
                (s.size, s.natural) = (s.size.max(here.size), s.natural.max(here.natural));
            }
        }
        if has_moved {
            for (n, rect) in &mut done.pictures[kept..] {
                *n = *n - was.images + here.images;
                rect.y += by;
            }
        }
    }
    replace(&mut done.pictures, stop.pictures..kept, std::mem::take(&mut page.pictures));
    if let Some(end) = done.stops.last() {
        (page.size, page.natural_width) = (Size::new(end.size, end.at.y), end.natural);
    }
    (page, done, stop, joint)
}
