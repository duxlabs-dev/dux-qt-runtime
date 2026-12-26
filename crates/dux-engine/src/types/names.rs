//! The members that a type declares itself, by name: eight bytes each, in one array with some room to spare.

use crate::atom::Atom;

use super::{Member, Slot};

/// The kind in the lowest two bits, the number above them.
#[derive(Clone, Copy)]
struct Declared(u32);

const PROP: u32 = 0;
const SIGNAL: u32 = 1;
const METHOD: u32 = 2;

impl Declared {
    fn new(m: Member) -> Self {
        let (kind, number) = match m {
            Member::Prop(slot) => (PROP, u32::try_from(slot).unwrap_or(u32::MAX)),
            Member::Signal(i) => (SIGNAL, i),
            Member::Method(i) => (METHOD, i),
            Member::Changed(_) => unreachable!("only the property is declared"),
        };
        assert!(number < 1 << 30, "too many members");
        Self(number << 2 | kind)
    }

    #[inline]
    fn member(self) -> Member {
        let number = self.0 >> 2;
        match self.0 & 3 {
            PROP => Member::Prop(number as Slot),
            SIGNAL => Member::Signal(number),
            _ => Member::Method(number),
        }
    }
}

type Entry = Option<(Atom, Declared)>;
const _: () = assert!(size_of::<Entry>() == 8);

/// Open addressing in a power of two of places, at most three quarters of them taken.
#[derive(Default)]
pub(super) struct Names {
    places: Box<[Entry]>,
    len: usize,
}

impl Names {
    /// Names have consecutive numbers. The product spreads them over its upper half.
    #[inline]
    fn first(name: Atom) -> usize {
        (u64::from(name.number()).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize
    }

    #[inline]
    pub fn get(&self, name: Atom) -> Option<Member> {
        let mask = self.places.len().wrapping_sub(1);
        let mut at = Self::first(name);
        loop {
            // None too when there is no place at all.
            let (n, m) = (*self.places.get(at & mask)?)?;
            if n == name {
                return Some(m.member());
            }
            at += 1;
        }
    }

    pub fn reserve(&mut self, more: usize) {
        let places = ((self.len + more) * 4).div_ceil(3).next_power_of_two();
        if places > self.places.len() {
            let old = std::mem::replace(&mut self.places, vec![None; places].into_boxed_slice());
            old.into_iter().flatten().for_each(|(name, m)| *self.place(name) = Some((name, m)));
        }
    }

    /// Where the name is or goes.
    fn place(&mut self, name: Atom) -> &mut Entry {
        let mask = self.places.len() - 1;
        let mut at = Self::first(name) & mask;
        while self.places[at].is_some_and(|(n, _)| n != name) {
            at = (at + 1) & mask;
        }
        &mut self.places[at]
    }

    /// Whether the name was there before.
    pub fn insert(&mut self, name: Atom, m: Member) -> bool {
        self.reserve(1);
        let old = self.place(name).replace((name, Declared::new(m)));
        self.len += usize::from(old.is_none());
        old.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lead_to_the_last_member_of_that_name() {
        let mut names = Names::default();
        let atoms: Vec<_> = (0..200).map(|i| Atom::new(&format!("member{i}"))).collect();
        assert_eq!(names.get(atoms[0]), None);
        for (i, a) in atoms.iter().enumerate().take(150) {
            let m = match i % 3 {
                0 => Member::Prop(i),
                1 => Member::Signal(i as u32),
                _ => Member::Method(i as u32),
            };
            assert!(!names.insert(*a, m));
            assert_eq!(names.get(*a), Some(m));
        }
        assert!(names.insert(atoms[7], Member::Prop((1 << 30) - 1)));
        assert_eq!(names.get(atoms[7]), Some(Member::Prop((1 << 30) - 1)));
        assert_eq!(names.get(atoms[8]), Some(Member::Method(8)));
        assert_eq!(names.get(atoms[149]), Some(Member::Method(149)));
        assert!(atoms[150..].iter().all(|a| names.get(*a).is_none()));
        assert_eq!(names.len, 150);
        assert_eq!(names.places.len(), 256);
    }
}
