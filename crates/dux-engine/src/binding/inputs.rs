//! Keep one input inline. Longer lists in the same component usually
//! arrive consecutively, so append them to a single buffer.
use super::{Handle, Record};
use crate::object::{Obj, WeakObj};
use rustc_hash::FxHashSet;
use std::cell::RefCell;
use std::rc::Rc;

/// What a binding read.
#[derive(Default)]
pub(super) struct Dependency {
    pub source: WeakObj,
    pub slot: u32,
    /// The reader's number in the source's list.
    pub number: u32,
}

/// The inputs of a long run so far. A loop over a list asks the list for its length and its items at every step, which
/// must not take a look at all that the run read before.
#[derive(Default)]
pub(crate) struct Known {
    /// So many of the binding's inputs are in here.
    upto: usize,
    all: FxHashSet<(usize, u32)>,
}

impl Known {
    /// Whether the first `len` inputs have this one.
    pub(super) fn has(&mut self, inputs: &Inputs, len: usize, obj: &Obj, slot: u32) -> bool {
        if len < self.upto {
            *self = Self::default()
        }
        for i in self.upto..len {
            self.all.extend(inputs.at(i, |source, slot| (source.address(), slot)));
        }
        self.upto = len;
        self.all.contains(&(obj.address(), slot))
    }
}

/// In two words, as every binding has one. Few have more than three, so only those take a list that can grow.
#[derive(Default)]
pub(super) enum Inputs {
    #[default]
    Empty,
    /// With the slot in what the kind leaves of its word.
    One {
        source: WeakObj,
        number: u32,
        slot: [u8; 3],
    },
    Two(Box<[Dependency; 2]>),
    Three(Box<[Dependency; 3]>),
    Range {
        edges: Rc<RefCell<Vec<Dependency>>>,
        start: u32,
        len: [u8; 2],
    },
    #[allow(clippy::box_collection)] // Three words are too many here.
    Many(Box<Vec<Dependency>>),
}

#[inline(always)]
fn wide([a, b, c]: [u8; 3]) -> u32 {
    u32::from_le_bytes([a, b, c, 0])
}

#[inline(always)]
fn span(start: u32, len: [u8; 2]) -> std::ops::Range<usize> {
    let start = start as usize;
    start..start + usize::from(u16::from_le_bytes(len))
}

impl Inputs {
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::One { .. } => 1,
            Self::Two(_) => 2,
            Self::Three(_) => 3,
            Self::Range { len, .. } => u16::from_le_bytes(*len).into(),
            Self::Many(list) => list.len(),
        }
    }

    /// Looks at one of them, by its place.
    #[inline]
    pub fn at<T>(&self, i: usize, look: impl FnOnce(&WeakObj, u32) -> T) -> Option<T> {
        let d = match self {
            Self::One { source, slot, .. } if i == 0 => return Some(look(source, wide(*slot))),
            Self::Empty | Self::One { .. } => return None,
            Self::Two(list) => list.get(i)?,
            Self::Three(list) => list.get(i)?,
            Self::Many(list) => list.get(i)?,
            Self::Range { edges, start, len } => {
                let edges = edges.borrow();
                let d = edges[span(*start, *len)].get(i)?;
                return Some(look(&d.source, d.slot));
            }
        };
        Some(look(&d.source, d.slot))
    }

    /// Gives one another number, made from the one it has.
    pub fn renumber(&mut self, i: usize, new: impl FnOnce(u32) -> u32) {
        let list = match self {
            Self::Empty => return,
            Self::One { number, .. } => return *number = new(*number),
            Self::Two(list) => &mut list[..],
            Self::Three(list) => &mut list[..],
            Self::Many(list) => &mut list[..],
            Self::Range { edges, start, len } => {
                let d = &mut edges.borrow_mut()[span(*start, *len)][i];
                return d.number = new(d.number);
            }
        };
        list[i].number = new(list[i].number);
    }

    #[expect(clippy::mem_forget, reason = "it was empty")]
    #[inline]
    pub fn push(&mut self, handle: &Handle, input: Dependency) {
        if matches!(self, Self::Empty) {
            std::mem::forget(std::mem::replace(self, Self::one(input)));
        } else {
            self.append(handle, input);
        }
    }

    fn append(&mut self, handle: &Handle, input: Dependency) {
        match self {
            Self::Empty => unreachable!(),
            Self::Many(list) => list.push(input),
            Self::One { source, number, slot } => {
                let first = Dependency { source: std::mem::take(source), slot: wide(*slot), number: *number };
                if let Handle::Many(block, _) = handle
                    && let Some(edges) = &block.edges
                {
                    let edges = edges.get_or_init(|| {
                        let n = block.rows.as_ref().map_or(0, |r| r.inputs());
                        Rc::new(RefCell::new(Vec::with_capacity(n)))
                    });
                    let mut v = edges.borrow_mut();
                    if let Ok(start) = u32::try_from(v.len()) {
                        v.push(first);
                        v.push(input);
                        *self = Self::Range { edges: edges.clone(), start, len: 2u16.to_le_bytes() };
                        return;
                    }
                }
                *self = Self::Two(Box::new([first, input]));
            }
            Self::Two(two) => {
                let [a, b] = std::mem::take(&mut **two);
                *self = Self::Three(Box::new([a, b, input]));
            }
            Self::Three(three) => {
                let mut list = Vec::with_capacity(6);
                list.extend(std::mem::take(&mut **three));
                list.push(input);
                *self = Self::Many(Box::new(list));
            }
            Self::Range { edges, start, len } => {
                let mut v = edges.borrow_mut();
                let mine = span(*start, *len);
                if v.len() == mine.end
                    && let Some(more) = u16::from_le_bytes(*len).checked_add(1)
                {
                    v.push(input);
                    *len = more.to_le_bytes();
                    return;
                }
                // A nested evaluation or a branch change put another list
                // after this one. Move the surviving prefix just once.
                let mut list = Vec::with_capacity(mine.len() + 1);
                list.extend(v[mine].iter_mut().map(std::mem::take));
                drop(v);
                list.push(input);
                *self = Self::of(list);
            }
        }
    }

    fn one(d: Dependency) -> Self {
        let [a, b, c, over] = d.slot.to_le_bytes();
        // The text of so many properties has more bytes than a file's size has numbers.
        assert_eq!(over, 0, "too many properties");
        Self::One { source: d.source, number: d.number, slot: [a, b, c] }
    }

    /// A list of the binding's own, which it stays: back at one input or none, the next would take another segment of
    /// the block each time a branch changes.
    fn of(list: Vec<Dependency>) -> Self {
        let mut all = list.into_iter();
        match all.len() {
            2 => Self::Two(Box::new(std::array::from_fn(|_| all.next().unwrap_or_default()))),
            3 => Self::Three(Box::new(std::array::from_fn(|_| all.next().unwrap_or_default()))),
            _ => Self::Many(Box::new(all.collect())),
        }
    }

    pub fn compact(&mut self) {
        match self {
            Self::Many(list) => list.shrink_to_fit(),
            Self::Range { edges, .. } => edges.borrow_mut().shrink_to_fit(),
            _ => {}
        }
    }

    #[inline]
    pub fn truncate(&mut self, at: usize, record: &Record) {
        if self.len() <= at {
            return;
        }
        self.remove_tail(at, record)
    }

    fn remove_tail(&mut self, at: usize, record: &Record) {
        // Removing a reader only drops a weak reference. It cannot invoke a handler.
        let remove = |d: Dependency| {
            if let Some(o) = d.source.upgrade()
                && !o.is_ending()
            {
                o.remove_reader(d.slot as usize, record, d.number);
            }
        };
        let keep = |list: &mut [Dependency]| {
            let (stay, go) = list.split_at_mut(at);
            go.iter_mut().map(std::mem::take).for_each(remove);
            Self::of(stay.iter_mut().map(std::mem::take).collect())
        };
        match self {
            Self::Empty => {}
            Self::One { source, number, slot } => {
                remove(Dependency { source: std::mem::take(source), slot: wide(*slot), number: *number });
                *self = Self::Empty;
            }
            Self::Two(list) => *self = keep(&mut **list),
            Self::Three(list) => *self = keep(&mut **list),
            Self::Many(list) => list.drain(at..).for_each(remove),
            Self::Range { edges, start, len } => {
                for d in &mut edges.borrow_mut()[span(*start, *len)][at..] {
                    remove(std::mem::take(d));
                }
                // Keep the empty range. Repeated branch changes must never
                // append another segment for this record.
                *len = u16::try_from(at).unwrap_or(u16::MAX).to_le_bytes();
            }
        }
    }
}

#[test]
fn a_binding_keeps_its_inputs_in_two_words() {
    assert_eq!(size_of::<Inputs>(), 16);
}
