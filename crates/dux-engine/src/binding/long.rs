//! The readers of a property that has many, such as a color of the theme.
//! Each gets a number when it comes. Its edge keeps it, so that it finds its
//! place again without a walk along all the others.

use super::{Record, WeakHandle};
use std::rc::Weak;

/// Above this a list keeps the numbers of its readers.
pub(crate) const LONG: usize = 16;

/// In the order they came, which is the order they are told in.
#[derive(Clone)]
pub(crate) struct Long {
    /// A place someone left is empty until half of them are.
    readers: Vec<WeakHandle>,
    /// Ascending. 0 for those who came while the list was short.
    numbers: Vec<u32>,
    left: usize,
}

impl Long {
    pub fn new(readers: impl Iterator<Item = WeakHandle>) -> Self {
        let readers: Vec<_> = readers.collect();
        Self { numbers: vec![0; readers.len()], readers, left: 0 }
    }

    /// Those who left are among them, and can't be upgraded.
    pub fn all(&self) -> &[WeakHandle] {
        &self.readers
    }

    /// With their numbers.
    pub fn present(&self) -> impl Iterator<Item = (u32, &WeakHandle)> {
        self.numbers.iter().copied().zip(&self.readers).filter(|(_, w)| !w.is_empty())
    }

    pub fn len(&self) -> usize {
        self.readers.len() - self.left
    }

    pub fn push(&mut self, number: u32, reader: WeakHandle) {
        if self.readers.len() == self.readers.capacity() {
            // Twice as much would be a page or more of nothing for each token of the theme.
            let more = self.readers.len() / 4;
            self.readers.reserve_exact(more.max(LONG));
            self.numbers.reserve_exact(more.max(LONG));
        }
        self.numbers.push(number);
        self.readers.push(reader);
    }

    pub fn find(&self, number: u32, b: &Record) -> Option<usize> {
        place(&self.numbers, number, |&n| n, |i| Some(&self.readers[i]), b)
    }

    pub fn is_last(&self, b: &Record) -> bool {
        self.readers.last().is_some_and(|w| w.is(b))
    }

    /// The only one there is. Its place needn't be the first.
    pub fn single(&self) -> Option<&WeakHandle> {
        if self.len() == 1 { self.present().next().map(|(_, w)| w) } else { None }
    }

    pub fn remove(&mut self, at: usize) -> WeakHandle {
        let reader = std::mem::replace(&mut self.readers[at], WeakHandle::One(Weak::new()));
        self.left += 1;
        if self.left > LONG && self.left * 2 > self.readers.len() {
            let mut stays = self.readers.iter().map(|w| !w.is_empty());
            self.numbers.retain(|_| stays.next().unwrap_or(true));
            self.readers.retain(|w| !w.is_empty());
            self.left = 0;
            self.shrink(self.readers.len() * 2);
        }
        reader
    }

    pub fn shrink(&mut self, to: usize) {
        self.readers.shrink_to(to);
        self.numbers.shrink_to(to);
    }
}

/// Where a reader is in a list, by the number it got when it came. If it has
/// another by now, or came while the list kept none, it is looked for.
pub(crate) fn place<'a, T>(
    list: &[T],
    number: u32,
    number_of: impl Fn(&T) -> u32,
    reader: impl Fn(usize) -> Option<&'a WeakHandle>,
    b: &Record,
) -> Option<usize> {
    // Numbers can start over. Their distance to the last one still ascends.
    let last = number_of(list.last()?);
    let age = |n: u32| last.wrapping_sub(n);
    // The last strong handle of a block may be gone while its records leave.
    let gone = |i: usize| reader(i).is_some_and(|w| !w.is_empty() && w.upgrade().is_none());
    let is = |i: usize| reader(i).is_some_and(|w| w.is(b));
    list.binary_search_by(|x| age(number).cmp(&age(number_of(x))))
        .ok()
        .filter(|&i| is(i) || gone(i))
        .or_else(|| from_ends(list.len(), is))
        .or_else(|| from_ends(list.len(), gone))
}

/// Where one that `is` is, looked for from both ends: what has many readers
/// mostly loses them in their order or in the opposite one.
pub(crate) fn from_ends(len: usize, is: impl Fn(usize) -> bool) -> Option<usize> {
    let last = len.wrapping_sub(1);
    (0..len.div_ceil(2)).find_map(|i| [last - i, i].into_iter().find(|&i| is(i)))
}

#[test]
fn found_from_both_ends() {
    for n in 0..6 {
        assert!((0..n).all(|v| from_ends(n, |i| i == v) == Some(v)), "{n}");
        assert_eq!(from_ends(n, |i| i == n), None);
    }
}
