//! The memory of pixels.

use std::fmt;
use std::ops::{Deref, DerefMut};

use memmap2::MmapMut;

/// Bytes that are gone from the process once they are dropped. An allocator keeps large blocks that were freed: macOS's
/// counts them as ours, and glibc's no longer returns them by itself after the first one.
pub struct Buffer(Held);

enum Held {
    Vec(Vec<u8>),
    Map(MmapMut),
}

/// What a mapping of its own is worth.
const LARGE: usize = 1 << 20;

impl Buffer {
    pub fn zeroed(len: usize) -> Self {
        let map = (len >= LARGE).then(|| MmapMut::map_anon(len).ok()).flatten();
        // Huge pages would spare most page faults, but the kernel may move memory around for the first ones, which takes
        // far longer.
        Self(map.map_or_else(|| Held::Vec(vec![0; len]), Held::Map))
    }

    pub fn copy_of(bytes: &[u8]) -> Self {
        if bytes.len() < LARGE {
            return bytes.to_vec().into();
        }
        let mut new = Self::zeroed(bytes.len());
        new.copy_from_slice(bytes);
        new
    }

    /// What is large is copied out.
    pub fn into_vec(self) -> Vec<u8> {
        match self.0 {
            Held::Vec(v) => v,
            Held::Map(m) => m.to_vec(),
        }
    }
}

/// Without copying: one that is to stay for long goes through [`Buffer::copy_of`].
impl From<Vec<u8>> for Buffer {
    fn from(v: Vec<u8>) -> Self {
        Self(Held::Vec(v))
    }
}

impl FromIterator<u8> for Buffer {
    fn from_iter<T: IntoIterator<Item = u8>>(bytes: T) -> Self {
        Vec::from_iter(bytes).into()
    }
}

impl Deref for Buffer {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match &self.0 {
            Held::Vec(v) => v,
            Held::Map(m) => m,
        }
    }
}

impl DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.0 {
            Held::Vec(v) => v,
            Held::Map(m) => m,
        }
    }
}

impl AsRef<[u8]> for Buffer {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl Clone for Buffer {
    fn clone(&self) -> Self {
        Self::copy_of(self)
    }
}

impl PartialEq for Buffer {
    fn eq(&self, other: &Self) -> bool {
        self[..] == other[..]
    }
}

impl fmt::Debug for Buffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Buffer({} bytes)", self.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_and_large_ones_are_alike() {
        for len in [0, 5, LARGE - 1, LARGE, LARGE + 3] {
            let mut a = Buffer::zeroed(len);
            assert!(a.len() == len && a.iter().all(|v| *v == 0));
            assert_eq!(matches!(a.0, Held::Map(_)), len >= LARGE);
            if let Some(last) = a.last_mut() {
                *last = 7;
            }
            let b = a.clone();
            assert!(a == b && a == Buffer::from(b.clone().into_vec()));
            assert_eq!(b.last().copied(), (len > 0).then_some(7));
        }
    }
}
