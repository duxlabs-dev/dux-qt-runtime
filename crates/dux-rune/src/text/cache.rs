//! What was made before, to be found again by its content.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::rc::{Rc, Weak};

/// Mixes by multiplying, as FxHash does, but with both halves of the product: short texts that differ in two letters
/// would share a hash otherwise. The keys are the app's own strings and numbers.
#[derive(Clone, Copy)]
pub struct Fx(u64);

const SEED: u64 = 0x9e37_79b9_7f4a_7c15;

impl Default for Fx {
    fn default() -> Self {
        Self(SEED)
    }
}

impl Fx {
    fn add(&mut self, v: u64) {
        let product = u128::from(self.0 ^ v) * u128::from(SEED);
        // Turned, so that two equal words in a row don't meet at nothing.
        self.0 = (product as u64 ^ (product >> 64) as u64).rotate_left(23).wrapping_add(SEED);
    }
}

impl Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        let mut last = [0; 8];
        last[..rest.len()].copy_from_slice(rest);
        self.add(u64::from_le_bytes(last) ^ ((bytes.len() as u64) << 56));
    }
    fn write_u8(&mut self, v: u8) {
        self.add(v.into());
    }
    fn write_u16(&mut self, v: u16) {
        self.add(v.into());
    }
    fn write_u32(&mut self, v: u32) {
        self.add(v.into());
    }
    fn write_u64(&mut self, v: u64) {
        self.add(v);
    }
    fn write_usize(&mut self, v: usize) {
        self.add(v as u64);
    }
}

pub type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

pub fn hash_of(v: impl Hash) -> u64 {
    let mut h = Fx::default();
    v.hash(&mut h);
    h.finish()
}

/// Finds what is in use, which others own, and a little of what was in use last.
///
/// Entries sit under their key's hash and hold the key themselves, so a lookup needs no owned key.
pub struct Cache<T> {
    /// Each with the generation it is in.
    all: FxMap<u64, (Weak<T>, u32)>,
    /// How many of them there were after the last sweep.
    swept: usize,
    /// Two generations: what wasn't asked for while one filled up is dropped with the next.
    young: Vec<Rc<T>>,
    old: Vec<Rc<T>>,
    generation: u32,
    weight: usize,
    limit: usize,
    weigh: fn(&T) -> usize,
}

impl<T> Cache<T> {
    /// Keeps up to twice `limit` of what nobody else does, in the units of `weigh`.
    pub fn new(limit: usize, weigh: fn(&T) -> usize) -> Self {
        Self {
            all: FxMap::default(),
            swept: 0,
            young: Vec::new(),
            old: Vec::new(),
            generation: 1,
            weight: 0,
            limit,
            weigh,
        }
    }

    pub fn get(&mut self, hash: u64, same: impl Fn(&T) -> bool) -> Option<Rc<T>> {
        let (v, generation) = self.all.get(&hash)?;
        let (v, generation) = (v.upgrade().filter(|v| same(v))?, *generation);
        // The old generation alone holds it.
        if generation != self.generation && Rc::strong_count(&v) == 2 {
            self.keep(hash, &v);
        }
        Some(v)
    }

    pub fn insert(&mut self, hash: u64, v: &Rc<T>) {
        if self.all.len() >= 2 * self.swept + 64 {
            self.sweep();
        }
        self.all.insert(hash, (Rc::downgrade(v), 0));
        self.keep(hash, v);
    }

    fn keep(&mut self, hash: u64, v: &Rc<T>) {
        let weight = (self.weigh)(v);
        // A large one would drive all others out.
        if weight > self.limit / 4 {
            return;
        }
        if self.weight + weight > self.limit {
            self.old = std::mem::take(&mut self.young);
            self.weight = 0;
            self.generation = self.generation.wrapping_add(1).max(1);
        }
        if let Some(e) = self.all.get_mut(&hash) {
            e.1 = self.generation;
        }
        self.weight += weight;
        self.young.push(v.clone());
    }

    pub fn each(&self, f: impl Fn(&T)) {
        self.all.values().filter_map(|v| v.0.upgrade()).for_each(|v| f(&v));
    }

    /// Lets go of the places of what is gone.
    pub fn sweep(&mut self) {
        self.all.retain(|_, v| v.0.strong_count() > 0);
        self.swept = self.all.len();
        if self.all.capacity() > 4 * self.swept + 256 {
            self.all.shrink_to(2 * self.swept);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new(self.limit, self.weigh);
    }

    /// How many there still are.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.all.values().filter(|v| v.0.strong_count() > 0).count()
    }
}
