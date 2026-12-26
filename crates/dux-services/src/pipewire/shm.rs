//! Memory that is shared with the PipeWire server.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::{AsFd, AsRawFd};
use std::sync::atomic::{AtomicU32, AtomicU64};

use memmap2::{MmapOptions, MmapRaw};

/// Other processes write to it at any time, so it is only seen as atomic numbers.
pub struct Map(MmapRaw);

impl Map {
    pub fn new(fd: impl AsFd, offset: u32, size: u32) -> io::Result<Self> {
        // Reading behind the end would end the process.
        let length = u64::try_from(rustix::fs::fstat(&fd)?.st_size).unwrap_or_default();
        if size == 0 || u64::from(offset) + u64::from(size) > length {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let size = usize::try_from(size).map_err(|_| io::ErrorKind::InvalidInput)?;
        MmapOptions::new().offset(offset.into()).len(size).map_raw(fd.as_fd().as_raw_fd()).map(Self)
    }

    /// The address of an aligned value that is inside of the mapping.
    fn at<T>(&self, at: usize) -> Option<*const T> {
        let value = self.0.as_ptr().wrapping_add(at).cast::<T>();
        let inside = at.checked_add(size_of::<T>())? <= self.0.len() && value.is_aligned();
        inside.then_some(value)
    }

    pub fn word(&self, at: usize) -> Option<&AtomicU32> {
        // SAFETY: `at` checked the bounds and the alignment. The mapping lives as long as `self`, and any bytes are a
        // number.
        self.at(at).map(|word| unsafe { &*word })
    }

    pub fn long(&self, at: usize) -> Option<&AtomicU64> {
        // SAFETY: as in `word`.
        self.at(at).map(|long| unsafe { &*long })
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::OwnedFd;
    use std::sync::atomic::Ordering::Relaxed;

    use rustix::fs::{MemfdFlags, ftruncate, memfd_create};

    use super::*;

    fn memory(size: u64) -> OwnedFd {
        let fd = memfd_create("test", MemfdFlags::CLOEXEC).unwrap();
        ftruncate(&fd, size).unwrap();
        fd
    }

    #[test]
    fn is_shared() {
        let fd = memory(20_000);
        let (whole, part) = (Map::new(&fd, 0, 20_000).unwrap(), Map::new(&fd, 9_000, 100).unwrap());
        part.word(4).unwrap().store(7, Relaxed);
        assert_eq!(whole.word(9_004).unwrap().load(Relaxed), 7);
    }

    #[test]
    fn has_an_end() {
        let fd = memory(4096);
        assert!(Map::new(&fd, 0, 4097).is_err());
        assert!(Map::new(&fd, u32::MAX, u32::MAX).is_err());
        assert!(Map::new(&fd, 0, 0).is_err());
        let map = Map::new(&fd, 8, 24).unwrap();
        assert!(map.word(20).is_some() && map.long(16).is_some());
        assert!(map.word(24).is_none() && map.long(20).is_none() && map.word(2).is_none());
        assert!(map.word(usize::MAX).is_none() && map.word(usize::MAX - 8).is_none());
    }
}
