//! What tells two versions of a document apart, which is all that undoing has to keep of them.

use std::rc::Rc;

use dux_scene::FontSpec;
use smallvec::SmallVec;

use super::edit::Places;
use super::{Block, Document, List, Table};

/// What two lists don't share, and where it starts.
#[derive(Debug)]
struct Part<T> {
    at: usize,
    of: [Box<[T]>; 2],
}

impl<T: Clone> Part<T> {
    fn new(a: &[T], b: &[T], same: fn(&(&T, &T)) -> bool) -> Self {
        let at = a.iter().zip(b).take_while(same).count();
        let (a, b) = (&a[at..], &b[at..]);
        let tail = a.iter().rev().zip(b.iter().rev()).take_while(same).count();
        Self { at, of: [a, b].map(|l| l[..l.len() - tail].into()) }
    }

    fn apply(&self, to: &mut Vec<T>, to_second: bool) {
        let [there, new] = [!to_second, to_second].map(|second| &self.of[usize::from(second)]);
        to.splice(self.at..self.at + there.len(), new.iter().cloned());
    }
}

#[derive(Debug)]
pub struct Difference {
    /// Where the blocks start that aren't the same, and what each has there: mostly one, or none.
    at: usize,
    blocks: [SmallVec<[Rc<Block>; 1]>; 2],
    tables: Part<Rc<Table>>,
    lists: Part<List>,
    /// The font of both.
    base: Rc<FontSpec>,
}

impl Difference {
    pub fn new(a: &Document, b: &Document) -> Self {
        let [at, tail] = a.blocks.common(&b.blocks);
        let rest = |d: &Document| d.blocks.range(at..d.blocks.len() - tail).cloned().collect();
        Self {
            at,
            blocks: [a, b].map(rest),
            tables: Part::new(&a.tables, &b.tables, |(a, b)| Rc::ptr_eq(a, b)),
            lists: Part::new(&a.lists, &b.lists, |(a, b)| a == b),
            base: a.base.clone(),
        }
    }

    /// Makes the second version of the first one, or the other way round. Their font may be another by now.
    pub fn apply(&self, to: &Document, to_second: bool) -> Document {
        let mut out = to.clone();
        let [there, new] = [!to_second, to_second].map(|second| &self.blocks[usize::from(second)]);
        let mut new = new.clone();
        if self.base != out.base {
            for b in new.iter_mut().filter(|b| b.has_looks()) {
                Rc::make_mut(b).rebase(&self.base, &out.base);
            }
        }
        out.blocks.splice(self.at..self.at + there.len(), new);
        self.tables.apply(&mut out.tables, to_second);
        self.lists.apply(&mut out.lists, to_second);
        out.places = Places::default();
        out
    }
}
