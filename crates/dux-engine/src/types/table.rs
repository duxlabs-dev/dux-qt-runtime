//! Stable member numbers across inheritance. Native classes have a single
//! contiguous table. A QML declaration appends a suffix, shared in turn by
//! all types based on that document.

use std::ops::{Index, IndexMut};
use std::rc::Rc;

#[derive(Clone)]
pub struct Table<T> {
    pub(super) native: Rc<Vec<T>>,
    last: Option<Rc<Suffix<T>>>,
}

#[derive(Clone)]
struct Suffix<T> {
    previous: Option<Rc<Suffix<T>>>,
    start: usize,
    entries: Vec<T>,
}

impl<T> Table<T> {
    pub(super) fn flat(entries: Vec<T>) -> Self {
        Self { native: Rc::new(entries), last: None }
    }

    pub fn len(&self) -> usize {
        self.last.as_ref().map_or(self.native.len(), |s| s.start + s.entries.len())
    }

    pub(super) fn shares_native(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.native, &o.native)
    }

    /// Whether documents added nothing to one that the other doesn't have.
    pub(super) fn shares_suffix(&self, o: &Self) -> bool {
        match (&self.last, &o.last) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        if let Some(item) = self.native.get(index) {
            return Some(item);
        }
        let mut s = self.last.as_deref()?;
        while index < s.start {
            s = s.previous.as_deref()?;
        }
        s.entries.get(index - s.start)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        (0..self.len()).map(|i| &self[i])
    }

    /// Start a derived type with exactly the space its declarations need.
    /// The first push already handles a single declaration without growing.
    pub(super) fn reserve(&mut self, count: usize) {
        if count <= 1 {
            return;
        }
        if self.last.is_none()
            && let Some(v) = Rc::get_mut(&mut self.native)
        {
            v.reserve_exact(count);
        } else if let Some(s) = self.last.as_mut().and_then(Rc::get_mut) {
            s.entries.reserve_exact(count);
        } else {
            self.last = Some(Rc::new(Suffix {
                start: self.len(),
                previous: self.last.take(),
                entries: Vec::with_capacity(count),
            }));
        }
    }

    pub(super) fn push(&mut self, entry: T) {
        // During construction this type alone owns the table it is filling.
        // The inherited prefix always has another owner, the base type.
        if self.last.is_none()
            && let Some(v) = Rc::get_mut(&mut self.native)
        {
            v.push(entry);
        } else if let Some(s) = self.last.as_mut().and_then(Rc::get_mut) {
            s.entries.push(entry);
        } else {
            self.last = Some(Rc::new(Suffix { start: self.len(), previous: self.last.take(), entries: vec![entry] }));
        }
    }
}

impl<T> Index<usize> for Table<T> {
    type Output = T;
    fn index(&self, index: usize) -> &T {
        self.get(index).expect("member index")
    }
}

impl<T: Clone> Table<T> {
    /// Native lookups stay flat. Copy a prefix only to extend it with native
    /// declarations. QML declarations will go in their own suffix.
    pub(super) fn inherited(base: Option<&Self>, declared: usize) -> Self {
        let Some(base) = base else { return Self::flat(Vec::with_capacity(declared)) };
        if declared == 0 {
            return base.clone();
        }
        let mut entries = Vec::with_capacity(base.len() + declared);
        entries.extend(base.iter().cloned());
        Self::flat(entries)
    }
}

impl<T: Clone> IndexMut<usize> for Table<T> {
    fn index_mut(&mut self, index: usize) -> &mut T {
        // A derived declaration may mark an inherited property required.
        if index < self.native.len() {
            return &mut Rc::make_mut(&mut self.native)[index];
        }
        let mut at = &mut self.last;
        loop {
            let s = Rc::make_mut(at.as_mut().expect("member index"));
            if index >= s.start {
                return &mut s.entries[index - s.start];
            }
            at = &mut s.previous;
        }
    }
}
