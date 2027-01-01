//! Looks again and again while the system has no watcher left to give. Qt does so every second too.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::os::unix::fs::{DirEntryExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::backend::Key;
use super::{Event, Interest};

pub const EVERY: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 1000 });

#[derive(Default)]
pub struct Looks(Mutex<Seen>);

#[derive(Default)]
struct Seen {
    files: BTreeMap<i32, File>,
    last: i32,
}

struct File {
    path: PathBuf,
    interest: Option<Interest>,
    stamp: Stamp,
    /// Of a directory.
    entries: BTreeMap<OsString, Stamp>,
}

/// What changes with a file.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    device: u64,
    inode: u64,
    folder: bool,
    size: u64,
    changed: (i64, i64),
}

impl Stamp {
    fn of(meta: &std::fs::Metadata) -> Self {
        let changed = (meta.ctime(), meta.ctime_nsec());
        Self { device: meta.dev(), inode: meta.ino(), folder: meta.is_dir(), size: meta.size(), changed }
    }
}

impl Looks {
    pub fn arm(&self, path: &Path, interest: Option<Interest>) -> io::Result<Key> {
        let meta = path.metadata()?;
        if interest.is_none() && !meta.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        // Nothing tells other attributes from what was written. Qt has only the names then as well.
        let interest = interest.filter(|interest| *interest != Interest::Names);
        let entries = if meta.is_dir() { entries(path, interest)? } else { BTreeMap::new() };
        let mut seen = self.seen();
        seen.last += 1;
        let key = seen.last;
        seen.files.insert(key, File { path: path.to_owned(), interest, stamp: Stamp::of(&meta), entries });
        Ok(Key(key))
    }

    pub fn disarm(&self, key: &Key) {
        self.seen().files.remove(&key.0);
    }

    fn seen(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn forget(&self) {
        self.seen().files.clear();
    }

    pub fn look(&self) -> Vec<Event> {
        let mut events = Vec::new();
        for (key, file) in &mut self.seen().files {
            let mut tell = |name, moved| events.push(Event { key: Key(*key), name, moved, written: false });
            let Ok(meta) = file.path.metadata() else {
                tell(None, true);
                continue;
            };
            let old = std::mem::replace(&mut file.stamp, Stamp::of(&meta));
            if (old.device, old.inode) != (file.stamp.device, file.stamp.inode) {
                tell(None, true);
                continue;
            }
            if !meta.is_dir() {
                if old != file.stamp {
                    tell(None, false);
                }
                continue;
            }
            // Names come and go with the directory's own time, but what is written in it doesn't show there.
            if old == file.stamp && file.interest.is_none() {
                continue;
            }
            let now = entries(&file.path, file.interest).unwrap_or_default();
            let old = std::mem::replace(&mut file.entries, now);
            let gone = old.keys().filter(|name| !file.entries.contains_key(*name));
            let other = file.entries.iter().filter(|(name, stamp)| old.get(*name) != Some(stamp)).map(|(name, _)| name);
            gone.chain(other).for_each(|name| tell(Some(name.clone()), false));
        }
        events
    }
}

/// Where only the names matter, as in a home directory, no entry is looked at.
fn entries(dir: &Path, interest: Option<Interest>) -> io::Result<BTreeMap<OsString, Stamp>> {
    let stamp = |entry: &std::fs::DirEntry| match interest {
        None => {
            // A folder made where a file was removed can get the file's number.
            let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            Some(Stamp { device: 0, inode: entry.ino(), folder, size: 0, changed: (0, 0) })
        }
        Some(_) => entry.metadata().ok().map(|meta| Stamp::of(&meta)),
    };
    Ok(std::fs::read_dir(dir)?.flatten().filter_map(|entry| Some((entry.file_name(), stamp(&entry)?))).collect())
}
