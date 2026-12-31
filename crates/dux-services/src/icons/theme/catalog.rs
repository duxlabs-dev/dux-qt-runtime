//! Which directories can contain a given name. Keep only fingerprints and
//! directory numbers. A collision costs a filesystem probe and can never
//! substitute a different icon or select a path supplied by the cache.

use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Most icons in a theme come in the same few sets of sizes.
pub(super) struct Catalog(Vec<(u64, Arc<[u32]>)>);

pub(in crate::icons) fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// Differs once an entry of the directory was added, removed or renamed.
pub(in crate::icons) fn stamp_of(m: &fs::Metadata) -> io::Result<u64> {
    let mut h = DefaultHasher::new();
    m.modified()?.hash(&mut h);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()).hash(&mut h);
    }
    Ok(h.finish())
}

fn stamp(dirs: &[PathBuf]) -> io::Result<u64> {
    let mut h = DefaultHasher::new();
    for dir in dirs {
        match fs::metadata(dir) {
            Ok(m) => stamp_of(&m)?.hash(&mut h),
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0u8.hash(&mut h),
            Err(e) => return Err(e),
        }
    }
    Ok(h.finish())
}

impl Catalog {
    pub(super) fn prepare(base: &Path, dirs: &[PathBuf]) -> io::Result<Self> {
        let key = hash(("icon-dirs-v1", dirs));
        let path = base.join(format!("{key:016x}"));
        let revision = hash((key, stamp(dirs)?));
        if let Some(c) = Self::load(&path, revision, dirs.len()) {
            return Ok(c);
        }
        let mut entries = Vec::new();
        for (i, dir) in dirs.iter().enumerate() {
            let files = match fs::read_dir(dir) {
                Ok(files) => files,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            for file in files {
                let file = file?.file_name();
                if let Some((name, "png" | "svg" | "xpm")) = file.to_str().and_then(|s| s.rsplit_once('.')) {
                    entries.push((hash(name), u32::try_from(i).map_err(io::Error::other)?));
                }
            }
        }
        entries.sort_unstable();
        entries.dedup();
        if revision != hash((key, stamp(dirs)?)) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let result = Self::group(entries.into_iter(), dirs.len()).ok_or(io::ErrorKind::InvalidData)?;
        let _ = result.save(&path, revision);
        Ok(result)
    }

    fn load(path: &Path, revision: u64, count: usize) -> Option<Self> {
        let data = super::super::read(path, 32 << 20).ok()?;
        let (header, body) = data.split_at_checked(8)?;
        if header != hash((revision, body)).to_le_bytes() || !body.len().is_multiple_of(12) {
            return None;
        }
        let pairs = body.as_chunks::<12>().0.iter().map(|pair| {
            let (name, index) = pair.split_at(8);
            (u64::from_le_bytes(name.try_into().unwrap()), u32::from_le_bytes(index.try_into().unwrap()))
        });
        Self::group(pairs, count)
    }

    fn group(entries: impl Iterator<Item = (u64, u32)>, count: usize) -> Option<Self> {
        let mut entries = entries.peekable();
        let mut names = Vec::new();
        let mut sets = HashSet::<Arc<[u32]>>::new();
        let mut dirs = Vec::new();
        while let Some(&(name, _)) = entries.peek() {
            dirs.clear();
            while let Some((_, index)) = entries.next_if(|&(key, _)| key == name) {
                if index as usize >= count {
                    return None;
                }
                dirs.push(index);
            }
            if !dirs.is_sorted() {
                return None;
            }
            let shared = sets.get(dirs.as_slice()).cloned().unwrap_or_else(|| {
                let set = Arc::<[u32]>::from(dirs.as_slice());
                sets.insert(set.clone());
                set
            });
            names.push((name, shared));
        }
        names.is_sorted_by_key(|p| p.0).then_some(Self(names))
    }

    fn save(&self, path: &Path, revision: u64) -> io::Result<()> {
        let count: usize = self.0.iter().map(|(_, dirs)| dirs.len()).sum();
        let mut data = Vec::with_capacity(8 + count * 12);
        data.extend([0; 8]);
        for (name, dirs) in &self.0 {
            for &i in dirs.iter() {
                data.extend(name.to_le_bytes());
                data.extend(i.to_le_bytes());
            }
        }
        let header = hash((revision, &data[8..]));
        data[..8].copy_from_slice(&header.to_le_bytes());
        fs::create_dir_all(path.parent().unwrap())?;
        crate::replace::write(path, &data).map(drop)
    }

    pub(super) fn candidates(&self, name: &str) -> impl Iterator<Item = usize> + '_ {
        let key = hash(name);
        let dirs = self.0.binary_search_by_key(&key, |p| p.0).ok().map_or(&[][..], |i| &*self.0[i].1);
        dirs.iter().map(|&i| i as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_sizes_preserve_directory_order() {
        let mut entries = [hash("a"), hash("b")].map(|key| [(key, 1), (key, 3)]).concat();
        entries.sort_unstable();
        let catalog = Catalog::group(entries.into_iter(), 4).unwrap();
        assert!(Arc::ptr_eq(&catalog.0[0].1, &catalog.0[1].1));
        for name in ["a", "b"] {
            assert_eq!(catalog.candidates(name).collect::<Vec<_>>(), [1, 3]);
        }
        assert_eq!(catalog.candidates("missing").next(), None);
        for bad in [[(1, 0), (1, 4)], [(1, 2), (1, 1)], [(2, 1), (1, 2)]] {
            assert!(Catalog::group(bad.into_iter(), 4).is_none());
        }
    }
}
