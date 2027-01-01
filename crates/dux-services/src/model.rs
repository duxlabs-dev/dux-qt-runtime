//! Lists of things that come, change, move and go, and refer to each other.

use std::ops::{Deref, DerefMut};

use crate::service::Observed;

/// Something in a list. It is never used again for something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u64);

/// What happened to a list. Changes that belong together arrive in this order for all lists of a service, so that
/// nothing refers to what was removed. What was added may refer to something that is only added next.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelEvent<T: Observed> {
    Added {
        index: usize,
        key: Key,
        value: Box<T>,
    },
    /// It is at this index after it was taken from where it was.
    Moved {
        index: usize,
        key: Key,
    },
    Changed(Key, T::Change),
    Removed(Key),
}

/// A list, which [`Model::apply`] keeps the same as the one the events come from.
#[derive(Clone, Debug)]
pub struct Model<T> {
    items: Vec<(Key, T)>,
    next: u64,
    /// Whether the keys are in order, as they are unless something was sorted in or moved.
    ascending: bool,
    /// Whether anything came, went or moved since [`Self::update`] last took this in.
    rearranged: bool,
    /// What may have changed since then, some of it more than once.
    touched: Vec<Key>,
    /// Whether anything may have.
    all_touched: bool,
}

impl<T> Default for Model<T> {
    fn default() -> Self {
        Self { items: Vec::new(), next: 0, ascending: true, rearranged: false, touched: Vec::new(), all_touched: false }
    }
}

impl<T: PartialEq> PartialEq for Model<T> {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items && self.next == other.next
    }
}

/// Something in a list, which notes when it is written to.
pub(crate) struct Entry<'a, T> {
    key: Key,
    value: &'a mut T,
    touched: &'a mut Vec<Key>,
}

impl<T> Deref for Entry<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value
    }
}

impl<T> DerefMut for Entry<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        if self.touched.last() != Some(&self.key) {
            self.touched.push(self.key);
        }
        self.value
    }
}

impl<T> Model<T> {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (Key, &T)> {
        self.items.iter().map(|(key, value)| (*key, value))
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn index_of(&self, key: Key) -> Option<usize> {
        if self.ascending {
            return self.items.binary_search_by_key(&key, |(other, _)| *other).ok();
        }
        self.items.iter().position(|(other, _)| *other == key)
    }

    pub fn get(&self, key: Key) -> Option<&T> {
        self.index_of(key).map(|index| &self.items[index].1)
    }

    pub fn find(&self, test: impl Fn(&T) -> bool) -> Option<Key> {
        self.items.iter().find(|(_, value)| test(value)).map(|(key, _)| *key)
    }

    /// The keys of all that aren't in `listed`.
    pub(crate) fn keys_except(&self, listed: &[Key]) -> Vec<Key> {
        self.iter().map(|(key, _)| key).filter(|key| !listed.contains(key)).collect()
    }

    /// Counts as a change of it, so that it is compared.
    pub(crate) fn get_mut(&mut self, key: Key) -> Option<&mut T> {
        let index = self.index_of(key)?;
        self.touched.push(key);
        Some(&mut self.items[index].1)
    }

    /// Counts as a change of all of them.
    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = (Key, &mut T)> {
        self.all_touched = true;
        self.items.iter_mut().map(|(key, value)| (*key, value))
    }

    /// Goes through all of them. Only those that are written to are compared later.
    pub(crate) fn each(&mut self, mut act: impl FnMut(Key, Entry<'_, T>)) {
        for (key, value) in &mut self.items {
            act(*key, Entry { key: *key, value, touched: &mut self.touched });
        }
    }

    /// Whether [`Self::update`] may find anything new here.
    pub(crate) fn is_touched(&self) -> bool {
        self.rearranged || self.all_touched || !self.touched.is_empty()
    }

    fn check_order(&mut self) {
        self.ascending = self.items.is_sorted_by_key(|(key, _)| *key);
    }

    pub(crate) fn push(&mut self, value: T) -> Key {
        let key = Key(self.next);
        self.next += 1;
        self.items.push((key, value));
        self.rearranged = true;
        key
    }

    pub(crate) fn remove(&mut self, key: Key) -> Option<T> {
        let index = self.index_of(key)?;
        self.rearranged = true;
        Some(self.items.remove(index).1)
    }

    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.ascending = true;
        self.rearranged = true;
    }

    /// Puts something new where it belongs in a sorted list: in front of its equals.
    pub(crate) fn sort_in<O: Ord>(&mut self, key: Key, order: impl Fn(&T) -> O) {
        let Some(old) = self.index_of(key) else { return };
        let item = self.items.remove(old);
        let wanted = order(&item.1);
        let index = self.items.iter().take_while(|(_, other)| order(other) < wanted).count();
        self.items.insert(index, item);
        self.rearranged = true;
        self.check_order();
    }

    /// Moves something that changed if it isn't where it belongs any more.
    pub(crate) fn resort<O: Ord>(&mut self, key: Key, order: impl Fn(&T) -> O) {
        let Some(index) = self.index_of(key) else { return };
        let sorted = |pair: &[(Key, T)]| order(&pair[0].1) <= order(&pair[1].1);
        if !self.items[index.saturating_sub(1)..self.items.len().min(index + 2)].windows(2).all(sorted) {
            self.sort_in(key, order);
        }
    }
}

/// What happened to a list, to be sent one after the other for all lists.
pub(crate) struct Difference<T: Observed> {
    pub added: Vec<ModelEvent<T>>,
    pub changed: Vec<ModelEvent<T>>,
    pub removed: Vec<ModelEvent<T>>,
}

impl<T: Observed> Model<T> {
    pub fn apply(&mut self, event: ModelEvent<T>) {
        match event {
            ModelEvent::Added { index, key, value } => {
                self.next = self.next.max(key.0 + 1);
                self.items.insert(index.min(self.items.len()), (key, *value));
                self.check_order();
            }
            ModelEvent::Moved { index, key } => {
                if let Some(old) = self.index_of(key) {
                    let item = self.items.remove(old);
                    self.items.insert(index.min(self.items.len()), item);
                    self.check_order();
                }
            }
            ModelEvent::Changed(key, change) => {
                if let Some(index) = self.index_of(key) {
                    self.items[index].1.apply(change);
                }
            }
            ModelEvent::Removed(key) => _ = self.remove(key),
        }
    }

    /// What makes this the same as `other`, which it is afterwards. Only what was touched there since it was last taken
    /// in here is looked at, so nothing else may change this list.
    pub(crate) fn update(&mut self, other: &mut Self) -> Difference<T> {
        let mut difference = Difference { added: Vec::new(), changed: Vec::new(), removed: Vec::new() };
        // What is newer than this was copied whole.
        let known = self.next;
        if std::mem::take(&mut other.rearranged) {
            self.rearrange(other, &mut difference);
        }
        // From here on, everything has the same place in both. The changes are told in the order of the list.
        if std::mem::take(&mut other.all_touched) {
            other.touched.clear();
            (0..self.items.len()).for_each(|index| self.compare(other, index, known, &mut difference));
        } else {
            let mut touched: Vec<_> = other.touched.iter().filter_map(|key| other.index_of(*key)).collect();
            other.touched.clear();
            touched.sort_unstable();
            touched.dedup();
            touched.into_iter().for_each(|index| self.compare(other, index, known, &mut difference));
        }
        difference
    }

    fn compare(&mut self, other: &Self, index: usize, known: u64, difference: &mut Difference<T>) {
        let (key, value) = &mut self.items[index];
        if key.0 < known {
            for change in value.changes_to(&other.items[index].1) {
                value.apply(change.clone());
                difference.changed.push(ModelEvent::Changed(*key, change));
            }
        }
    }

    /// Takes in what came, went and moved.
    fn rearrange(&mut self, other: &Self, difference: &mut Difference<T>) {
        let same = |(old, new): &(&(Key, T), &(Key, T))| old.0 == new.0;
        let start = self.items.iter().zip(&other.items).take_while(same).count();
        let (old, new) = (&self.items[start..], &other.items[start..]);
        let end = old.iter().rev().zip(new.iter().rev()).take_while(same).count();
        let mut target = start;
        for (key, value) in &new[..new.len() - end] {
            // Whatever is wanted and still here is further on. Keys only grow, so that a new one needs no search.
            let ahead = || self.items[target..].iter().position(|(other, _)| other == key);
            let old = if key.0 < self.next { ahead().map(|ahead| target + ahead) } else { None };
            match old {
                None => {
                    self.items.insert(target, (*key, value.clone()));
                    let value = Box::new(value.clone());
                    difference.added.push(ModelEvent::Added { index: target, key: *key, value });
                }
                // What is still in between, but not for long, doesn't put it in the wrong place.
                Some(old) if self.items[target..old].iter().all(|(key, _)| other.index_of(*key).is_none()) => {
                    target = old;
                }
                Some(old) => {
                    self.items[target..=old].rotate_right(1);
                    difference.added.push(ModelEvent::Moved { index: target, key: *key });
                }
            }
            target += 1;
        }
        let rest = start..self.items.len() - end;
        let gone = self.items.extract_if(rest, |(key, _)| other.index_of(*key).is_none());
        difference.removed.extend(gone.map(|(key, _)| ModelEvent::Removed(key)));
        (self.next, self.ascending) = (other.next, other.ascending);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::service::observed;
    use crate::variant::{Variant, VariantMap};

    observed! {
        pub struct Item / ItemChange {
            number / Number: u32 = 0,
            nested / Nested: VariantMap = VariantMap::new(),
        }
    }

    /// A list whose items count how often one is copied or compared.
    #[derive(Debug, Default, PartialEq)]
    struct Counted(u32);

    thread_local! { static LOOKED_AT: Cell<usize> = const { Cell::new(0) }; }

    impl Clone for Counted {
        fn clone(&self) -> Self {
            LOOKED_AT.set(LOOKED_AT.get() + 1);
            Self(self.0)
        }
    }

    impl Observed for Counted {
        type Change = u32;

        fn changes_to(&self, other: &Self) -> Vec<u32> {
            LOOKED_AT.set(LOOKED_AT.get() + 1);
            if self == other { Vec::new() } else { vec![other.0] }
        }

        fn apply(&mut self, change: u32) {
            self.0 = change;
        }
    }

    /// What [`Model::update`] has to tell, found by looking at everything.
    fn compare_all(known: &mut Vec<(Key, Item)>, other: &Model<Item>) -> Vec<ModelEvent<Item>> {
        let (mut added, mut changed, mut removed) = (Vec::new(), Vec::new(), Vec::new());
        let is_gone = |key: Key| !other.items.iter().any(|(other, _)| *other == key);
        let mut target = 0;
        for (key, value) in &other.items {
            match known.iter().position(|(other, _)| other == key) {
                None => {
                    known.insert(target, (*key, value.clone()));
                    added.push(ModelEvent::Added { index: target, key: *key, value: Box::new(value.clone()) });
                }
                Some(old) => {
                    changed.extend(known[old].1.changes_to(value).into_iter().map(|c| ModelEvent::Changed(*key, c)));
                    let in_place = old >= target && known[target..old].iter().all(|(key, _)| is_gone(*key));
                    let mut item = known.remove(old);
                    item.1 = value.clone();
                    if in_place {
                        target = old;
                    } else {
                        target -= usize::from(old < target);
                        added.push(ModelEvent::Moved { index: target, key: *key });
                    }
                    known.insert(target, item);
                }
            }
            target += 1;
        }
        known.retain(|(key, _)| {
            if is_gone(*key) {
                removed.push(ModelEvent::Removed(*key));
            }
            !is_gone(*key)
        });
        added.into_iter().chain(changed).chain(removed).collect()
    }

    #[test]
    fn a_copy_follows_the_events() {
        let mut random = 1_u32;
        let mut below = |limit: usize| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random >> 16) as usize % limit
        };
        // Those of the first list stay in the order they came in, those of the others don't.
        for (rounds, most, sorts) in [(2000, 8, false), (4000, 8, true), (1000, 40, true)] {
            let (mut model, mut known, mut copy) = (Model::<Item>::default(), Model::default(), Model::default());
            let mut expected = Vec::new();
            for round in 0..rounds {
                for _ in 0..below(6) {
                    let index = below(model.len() + 1);
                    let number = below(8) as u32;
                    match (below(9), model.items.get(index).map(|item| item.0)) {
                        (0, Some(key)) => _ = model.remove(key),
                        (1, Some(key)) => model.get_mut(key).unwrap().number = number,
                        (2, Some(key)) => {
                            let nested = &mut model.get_mut(key).unwrap().nested;
                            nested
                                .insert("at".into(), Variant::Map([("x".into(), Variant::Int(number.into()))].into()));
                        }
                        (3, Some(_)) => model.each(|_, mut item| {
                            if item.number == number {
                                item.number += 1;
                            }
                        }),
                        (4, Some(_)) => model.values_mut().for_each(|(_, item)| _ = item.nested.remove("at")),
                        (5, Some(key)) if sorts => model.sort_in(key, |item| item.number),
                        (6, Some(key)) if sorts => model.resort(key, |item| item.number),
                        (7, _) if below(40) == 0 => model.clear(),
                        _ if model.len() < most => _ = model.push(Item { number, ..Default::default() }),
                        _ => {}
                    }
                }
                let Difference { added, changed, removed } = known.update(&mut model);
                let events: Vec<_> = added.into_iter().chain(changed).chain(removed).collect();
                assert_eq!(events, compare_all(&mut expected, &model), "round {round}");
                for event in events {
                    copy.apply(event);
                }
                assert_eq!(copy.items, model.items);
                assert_eq!(known, model);
            }
            let Difference { added, changed, removed } = known.update(&mut model);
            assert!(added.is_empty() && changed.is_empty() && removed.is_empty());
        }
    }

    #[test]
    fn only_what_was_touched_is_looked_at() {
        let (mut model, mut known) = (Model::default(), Model::default());
        let keys: Vec<_> = (0..1000).map(|number| model.push(Counted(number))).collect();
        let mut looked_at = |model: &mut Model<Counted>| {
            LOOKED_AT.set(0);
            let Difference { added, changed, removed } = known.update(model);
            (added.len(), changed.len(), removed.len(), LOOKED_AT.get())
        };
        // One copy is kept and one is sent.
        assert_eq!(looked_at(&mut model), (1000, 0, 0, 2000));
        assert_eq!(looked_at(&mut model), (0, 0, 0, 0));
        model.get_mut(keys[500]).unwrap().0 = 1;
        assert_eq!(looked_at(&mut model), (0, 1, 0, 1));
        model.each(|key, mut item| {
            if key == keys[7] {
                item.0 = 8;
            }
        });
        assert_eq!(looked_at(&mut model), (0, 1, 0, 1));
        model.remove(keys[3]);
        model.push(Counted(3));
        assert_eq!(looked_at(&mut model), (1, 0, 1, 2));
    }

    #[test]
    fn equals_are_sorted_in_front_of_each_other() {
        let mut model = Model::default();
        let keys = [2, 1, 2, 3].map(|number| {
            let key = model.push(Item { number, ..Default::default() });
            model.sort_in(key, |item| item.number);
            key
        });
        assert_eq!(model.iter().map(|(key, _)| key).collect::<Vec<_>>(), [keys[1], keys[2], keys[0], keys[3]]);
    }
}
