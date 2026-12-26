//! Which directories can contain a given name. Keep only fingerprints and
//! directory numbers. A collision costs a filesystem probe and can never
//! substitute a different icon or select a path supplied by the cache.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

pub(super) struct Catalog(Vec<(u64, usize)>);

fn hash(value: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

fn stamp(dirs: &[PathBuf]) -> io::Result<u64> {
    let mut h = DefaultHasher::new();
    for dir in dirs {
        match fs::metadata(dir) {
            Ok(m) => {
                m.modified()?.hash(&mut h);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()).hash(&mut h);
                }
            }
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
                    entries.push((hash(name), i));
                }
            }
        }
        entries.sort_unstable();
        entries.dedup();
        if revision != hash((key, stamp(dirs)?)) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let result = Self(entries);
        let _ = result.save(&path, revision);
        Ok(result)
    }

    fn load(path: &Path, revision: u64, count: usize) -> Option<Self> {
        if fs::metadata(path).ok()?.len() > 32 * 1024 * 1024 {
            return None;
        }
        let data = fs::read(path).ok()?;
        let (header, body) = data.split_at_checked(8)?;
        if header != hash((revision, body)).to_le_bytes() || !body.len().is_multiple_of(12) {
            return None;
        }
        let mut entries = Vec::with_capacity(body.len() / 12);
        for pair in body.as_chunks::<12>().0 {
            let name = u64::from_le_bytes(pair[..8].try_into().ok()?);
            let index = u32::from_le_bytes(pair[8..].try_into().ok()?) as usize;
            if index >= count {
                return None;
            }
            entries.push((name, index));
        }
        entries.is_sorted().then_some(Self(entries))
    }

    fn save(&self, path: &Path, revision: u64) -> io::Result<()> {
        let mut data: Vec<u8> = Vec::with_capacity(8 + self.0.len() * 12);
        data.extend([0; 8]);
        for &(name, i) in &self.0 {
            data.extend(name.to_le_bytes());
            data.extend(u32::try_from(i).map_err(io::Error::other)?.to_le_bytes());
        }
        let header = hash((revision, &data[8..]));
        data[..8].copy_from_slice(&header.to_le_bytes());
        fs::create_dir_all(path.parent().unwrap())?;
        crate::replace::write(path, &data).map(drop)
    }

    pub(super) fn candidates(&self, name: &str) -> impl Iterator<Item = usize> + '_ {
        let key = hash(name);
        let start = self.0.partition_point(|&(k, _)| k < key);
        self.0[start..].iter().take_while(move |&&(k, _)| k == key).map(|&(_, index)| index)
    }
}
