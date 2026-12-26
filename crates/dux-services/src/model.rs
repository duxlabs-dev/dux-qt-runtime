//! Lists of things that come, change, move and go, and refer to each other.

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
#[derive(Clone, Debug, PartialEq)]
pub struct Model<T> {
    items: Vec<(Key, T)>,
    next: u64,
}

impl<T> Default for Model<T> {
    fn default() -> Self {
        Self { items: Vec::new(), next: 0 }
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

    pub(crate) fn get_mut(&mut self, key: Key) -> Option<&mut T> {
        self.items.iter_mut().find(|(other, _)| *other == key).map(|(_, value)| value)
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = (Key, &mut T)> {
        self.items.iter_mut().map(|(key, value)| (*key, value))
    }

    pub(crate) fn push(&mut self, value: T) -> Key {
        let key = Key(self.next);
        self.next += 1;
        self.items.push((key, value));
        key
    }

    pub(crate) fn remove(&mut self, key: Key) -> Option<T> {
        self.index_of(key).map(|index| self.items.remove(index).1)
    }

    pub(crate) fn clear(&mut self) {
        self.items.clear();
    }

    /// Puts something new where it belongs in a sorted list: in front of its equals.
    pub(crate) fn sort_in<O: Ord>(&mut self, key: Key, order: impl Fn(&T) -> O) {
        let Some(old) = self.index_of(key) else { return };
        let item = self.items.remove(old);
        let wanted = order(&item.1);
        let index = self.items.iter().take_while(|(_, other)| order(other) < wanted).count();
        self.items.insert(index, item);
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
            }
            ModelEvent::Moved { index, key } => {
                if let Some(old) = self.index_of(key) {
                    let item = self.items.remove(old);
                    self.items.insert(index.min(self.items.len()), item);
                }
            }
            ModelEvent::Changed(key, change) => {
                if let Some(value) = self.get_mut(key) {
                    value.apply(change);
                }
            }
            ModelEvent::Removed(key) => _ = self.remove(key),
        }
    }

    /// What makes this the same as `other`, which it is afterwards.
    pub(crate) fn update(&mut self, other: &Self) -> Difference<T> {
        let mut difference = Difference { added: Vec::new(), changed: Vec::new(), removed: Vec::new() };
        let mut target = 0;
        for (key, value) in &other.items {
            match self.index_of(*key) {
                None => {
                    self.items.insert(target, (*key, value.clone()));
                    let value = Box::new(value.clone());
                    difference.added.push(ModelEvent::Added { index: target, key: *key, value });
                }
                Some(old) => {
                    for change in self.items[old].1.changes_to(value) {
                        difference.changed.push(ModelEvent::Changed(*key, change));
                    }
                    // What is still in between, but not for long, doesn't put it in the wrong place.
                    let in_place =
                        old >= target && self.items[target..old].iter().all(|(k, _)| other.get(*k).is_none());
                    let mut item = self.items.remove(old);
                    item.1 = value.clone();
                    if in_place {
                        target = old;
                    } else {
                        target -= usize::from(old < target);
                        difference.added.push(ModelEvent::Moved { index: target, key: *key });
                    }
                    self.items.insert(target, item);
                }
            }
            target += 1;
        }
        self.items.retain(|(key, _)| {
            let keep = other.get(*key).is_some();
            if !keep {
                difference.removed.push(ModelEvent::Removed(*key));
            }
            keep
        });
        self.next = other.next;
        difference
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::observed;

    observed! {
        pub struct Item / ItemChange {
            number / Number: u32 = 0,
        }
    }

    #[test]
    fn a_copy_follows_the_events() {
        let mut random = 1_u32;
        let mut below = |limit: usize| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random >> 16) as usize % limit
        };
        let (mut model, mut known, mut copy) = (Model::<Item>::default(), Model::default(), Model::default());
        for _ in 0..2000 {
            for _ in 0..below(4) {
                let index = below(model.len() + 1);
                match (below(4), model.items.get(index).map(|item| item.0)) {
                    (0, Some(key)) => _ = model.remove(key),
                    (1, Some(key)) => model.get_mut(key).unwrap().number += 1,
                    (2, Some(_)) => {
                        let item = model.items.remove(index);
                        let index = below(model.len() + 1);
                        model.items.insert(index, item);
                    }
                    _ if model.len() < 8 => _ = model.push(Item::default()),
                    _ => {}
                }
            }
            let Difference { added, changed, removed } = known.update(&model);
            for event in added.into_iter().chain(changed).chain(removed) {
                copy.apply(event);
            }
            assert_eq!(copy.items, model.items);
            assert_eq!(known, model);
        }
        let Difference { added, changed, removed } = known.update(&model);
        assert!(added.is_empty() && changed.is_empty() && removed.is_empty());
    }

    #[test]
    fn equals_are_sorted_in_front_of_each_other() {
        let mut model = Model::default();
        let keys = [2, 1, 2, 3].map(|number| {
            let key = model.push(Item { number });
            model.sort_in(key, |item| item.number);
            key
        });
        assert_eq!(model.iter().map(|(key, _)| key).collect::<Vec<_>>(), [keys[1], keys[2], keys[0], keys[3]]);
    }
}
