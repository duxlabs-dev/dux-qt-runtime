//! Compiled units on disk, so that a source is compiled once.
//!
//! An entry is a file named after the hash of all that its unit depends on: the source, its URL and the version of the
//! compiler. It can't be out of date, only unused, and [`clean`] removes those not used for longest. Any number of
//! processes may share a directory. They write entries under a name of their own and rename them, so an entry is there
//! completely or not at all; one that a crash or the disk damaged fails its checksum and is written again. Windows can
//! refuse to replace or remove an entry that is in use. It stays as it is then, which is as good.
//!
//! The source in an entry is only for the places of errors. Deflating it would make the first start later, so entries are
//! written with it as it is, and [`deflate`] replaces them once there is time.
//!
//! A unit from the cache is its entry, mapped into memory. Nobody may write to an entry in place or cut it short: that
//! would pull the ground from under the processes that use it. Replacing and removing entries is fine.
//!
//! The directory belongs to its user: an entry holds bytecode, and running a forged one is not safe. One that can't be
//! written only costs time, so nothing here reports that.

use std::borrow::Cow;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

#[cfg(not(miri))]
use filebuffer::FileBuffer;
use xxhash_rust::xxh3::{Xxh3, xxh3_64};

use crate::block::Bytes;
use crate::unit::{Pos, Unit};
use crate::{Diagnostic, compile};

/// What came of a document.
pub type Loaded = Result<Arc<Unit>, Vec<Diagnostic>>;

const MAGIC: [u8; 8] = *b"dux-qml4";
/// Of an entry whose source may still be deflated.
const PLAIN: [u8; 8] = *b"dux-qml+";
/// The magic, the key and the checksum of what follows.
const HEADER: usize = 32;
const EXTENSION: &str = "unit";
const TEMPORARY: &str = "unit-tmp";
const PACKED: &str = "packed";

/// What a directory may hold.
pub const LIMIT: u64 = 256 << 20;
/// What a process writes before it looks at the size of the directory again.
const CLEAN_EVERY: u64 = LIMIT / 8;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Unit>();
};

/// The unit of a source, from the cache or compiled. Errors aren't cached.
///
/// Like for [`compile`], a `url` that ends in `.js` makes it a script.
pub fn load(url: &str, source: &str, cache_dir: &Path) -> Loaded {
    load_with(url, source, cache_dir, || compile(url, source))
}

fn entry_path(dir: &Path, key: u128, extension: &str) -> PathBuf {
    dir.join(format!("{key:032x}.{extension}"))
}

/// Map an existing unit without scheduling compilation on a miss.
pub fn lookup(url: &str, source: &str, cache_dir: &Path) -> Option<Unit> {
    let key = key(url, source);
    read(&entry_path(cache_dir, key, EXTENSION), key)
}

/// A hint for idle compilation only. Demand loads still validate the bytes.
pub fn missing(scan: &crate::Scan, dir: &Path) -> bool {
    let key = key(&scan.header.unit.url, &scan.source);
    !entry_path(dir, key, EXTENSION).metadata().is_ok_and(|m| m.is_file() && m.len() > HEADER as u64)
}

// pack_set skips sources below 512 bytes. Even the whole function set is smaller here,
// so writing a second file would only change the header.
fn initial_mark(unit: &Unit) -> [u8; 8] {
    if unit.code().len() < 512 { MAGIC } else { PLAIN }
}

/// Store a scan without mapping the entry or recording a use.
pub fn store(scan: crate::Scan, dir: &Path) {
    let key = key(&scan.header.unit.url, &scan.source);
    let path = entry_path(dir, key, EXTENSION);
    if let Ok(unit) = scan.load(None)
        && let Ok((size, _)) = write(&path, initial_mark(&unit), key, unit.bytes())
    {
        written(dir, size);
    }
}

pub(crate) fn load_with(
    url: &str,
    source: &str,
    cache_dir: &Path,
    make: impl FnOnce() -> Result<Unit, Vec<Diagnostic>>,
) -> Loaded {
    let key = key(url, source);
    let path = entry_path(cache_dir, key, EXTENSION);
    if let Some(unit) = read(&path, key) {
        return Ok(Arc::new(unit));
    }
    let unit = make()?;
    if let Ok((size, _)) = write(&path, initial_mark(&unit), key, unit.bytes()) {
        written(cache_dir, size);
        // The one in the file needs no memory of its own.
        if let Some(mapped) = read(&path, key) {
            return Ok(Arc::new(mapped));
        }
    }
    Ok(Arc::new(unit))
}

/// The entries this process used that aren't deflated yet.
static PLAIN_ONES: Mutex<Vec<(PathBuf, u128)>> = Mutex::new(Vec::new());

fn plain_ones(cache_dir: &Path) -> Vec<(PathBuf, u128)> {
    let mut all = PLAIN_ONES.lock().unwrap_or_else(PoisonError::into_inner);
    let of_dir = all.extract_if(.., |(path, _)| path.parent() == Some(cache_dir)).collect();
    if all.is_empty() {
        all.shrink_to_fit()
    }
    of_dir
}

/// Whether [`deflate`] has anything to do.
pub fn has_plain(cache_dir: &Path) -> bool {
    let all = PLAIN_ONES.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().any(|(path, _)| path.parent() == Some(cache_dir))
}

/// Replaces the entries this process used by ones with their sources deflated, for the next start. It takes as long as
/// reading all of them, so not on a thread that draws.
pub fn deflate(cache_dir: &Path) {
    for (path, key) in plain_ones(cache_dir) {
        // Another process may have been first.
        if let Some((unit, true)) = map(&path).and_then(|bytes| entry(bytes, key))
            && let Ok(bytes) = deflated(&unit)
        {
            // Without it the next start does this again.
            let _ = write(&path, MAGIC, key, &bytes);
        }
    }
}

/// What the next start gets for it.
pub fn as_deflated(unit: &Unit) -> Option<Unit> {
    Unit::open(Arc::new(deflated(unit).ok()?.into_owned()), 0)
}

fn deflated(unit: &Unit) -> io::Result<Cow<'_, [u8]>> {
    let (all, code) = (unit.bytes(), unit.code());
    if code.is_empty() {
        return Ok(all.into());
    }
    let packed = psychoscript::CompiledFunctions::pack(&code).map_err(|_| io::ErrorKind::InvalidData)?;
    Ok(packed.map_or(all.into(), |packed| [&all[..all.len() - code.len()], &packed].concat().into()))
}

/// Reads and loads files, on several threads. The results are in the order of the files, each of which is a URL and
/// where to find it.
pub fn load_all<U, P>(files: &[(U, P)], cache_dir: &Path) -> Vec<Loaded>
where
    U: AsRef<str> + Sync,
    P: AsRef<Path> + Sync,
{
    // More threads take longer to start than they save when everything is cached.
    let threads = thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(files.len().div_ceil(8));
    let results: Vec<OnceLock<Loaded>> = files.iter().map(|_| OnceLock::new()).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some((url, path)) = files.get(at) else { break };
            let _ = results[at].set(load_file(url.as_ref(), path.as_ref(), cache_dir));
        }
    };
    thread::scope(|scope| {
        for _ in 1..threads {
            // Deeply nested sources need more than the usual two megabytes. Without the thread the others do its part.
            let _ = thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, work);
        }
        work();
    });
    results.into_iter().map(|r| r.into_inner().expect("each index was taken once")).collect()
}

/// Loads all `.qml` and `.js` files below a directory, hidden directories left out. `url` names a file.
pub fn load_dir(dir: &Path, url: impl Fn(&Path) -> String, cache_dir: &Path) -> io::Result<Vec<(PathBuf, Loaded)>> {
    let mut paths = Vec::new();
    find(dir, &mut paths)?;
    let files: Vec<(String, PathBuf)> = paths.into_iter().map(|p| (url(&p), p)).collect();
    let loaded = load_all(&files, cache_dir);
    Ok(files.into_iter().map(|(_, path)| path).zip(loaded).collect())
}

fn find(dir: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        // Links to directories could lead in circles.
        if entry.file_type()?.is_dir() {
            if !entry.file_name().to_string_lossy().starts_with('.') {
                find(&path, paths)?;
            }
        } else if path.extension().is_some_and(|e| e == "qml" || e == "js") {
            paths.push(path);
        }
    }
    Ok(())
}

pub fn unreadable(url: &str, error: &io::Error) -> Loaded {
    let message = error.to_string();
    let message = message.split(" (os error").next().unwrap_or_default().to_owned();
    Err(vec![Diagnostic { url: url.into(), pos: Pos::default(), message }])
}

fn load_file(url: &str, path: &Path, cache_dir: &Path) -> Loaded {
    match fs::read(path) {
        // Like Qt, which replaces what isn't UTF-8.
        Ok(bytes) => load(url, &String::from_utf8_lossy(&bytes), cache_dir),
        Err(e) => unreadable(url, &e),
    }
}

/// Removes the entries not used for longest until the directory holds no more than `limit` bytes, and what crashed
/// processes left. Loading does this by itself with [`LIMIT`].
///
/// Nobody is disturbed: a process that is reading an entry keeps it, and one that wants it later compiles it.
pub fn clean(cache_dir: &Path, limit: u64) -> io::Result<()> {
    let now = SystemTime::now();
    let mut entries = Vec::new();
    for entry in fs::read_dir(cache_dir)?.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        let used = meta.modified().unwrap_or(now);
        match path.extension().and_then(|e| e.to_str()) {
            Some(EXTENSION) => entries.push((used, meta.len(), path)),
            Some(TEMPORARY) if now.duration_since(used).is_ok_and(|age| age > DAY) => drop(fs::remove_file(path)),
            _ => {}
        }
    }
    let mut size: u64 = entries.iter().map(|(_, size, _)| size).sum();
    if size <= limit {
        return Ok(());
    }
    entries.sort_unstable();
    for (_, bytes, path) in entries {
        // Some room, so that this isn't due again right away.
        if size <= limit / 4 * 3 {
            break;
        }
        if fs::remove_file(path).is_ok() {
            size -= bytes;
        }
    }
    Ok(())
}

/// Cleans up at a process's first write, and once in a while after it.
fn written(cache_dir: &Path, bytes: u64) {
    static SINCE: AtomicU64 = AtomicU64::new(CLEAN_EVERY);
    if SINCE.fetch_add(bytes, Ordering::Relaxed) + bytes >= CLEAN_EVERY && SINCE.swap(0, Ordering::Relaxed) > 0 {
        let _ = clean(cache_dir, LIMIT);
    }
}

/// A package built by a different compiler is ignored as a whole.
pub const VERSION: &str = env!("DUX_QML_VERSION");

/// Writes an entry with a package-relative URL. Keep the returned checksum in the host's manifest.
pub fn publish(dir: &Path, source: &str, unit: &Unit) -> io::Result<u64> {
    let head = unit.head().ok_or(io::ErrorKind::InvalidData)?;
    let key = key(head.url, source);
    write(&entry_path(dir, key, PACKED), MAGIC, key, &deflated(unit)?).map(|(_, sum)| sum)
}

/// Unlike a user cache hit this never changes access records or starts a cleaner.
pub fn packaged(dir: &Path, logical: &str, url: &str, source: &str, sum: u64) -> Option<Unit> {
    let key = key(logical, source);
    let bytes = map(&entry_path(dir, key, PACKED))?;
    unpack(bytes, logical, url, key, sum)
}

/// Validates the entry header and the URL in the unit before rebinding either the document or its script.
pub fn unpack(bytes: Bytes, logical: &str, url: &str, key: u128, sum: u64) -> Option<Unit> {
    // Check against the manifest even if a replacement file has a valid checksum of its own.
    if (*bytes).as_ref().get(24..HEADER)? != sum.to_le_bytes() {
        return None;
    }
    let (mut unit, _) = entry(bytes, key)?;
    if unit.head()?.url != logical {
        return None;
    }
    unit.install(url);
    Some(unit)
}

fn key(url: &str, source: &str) -> u128 {
    let mut hash = Xxh3::new();
    hash.update(VERSION.as_bytes());
    hash.update(&(url.len() as u64).to_le_bytes());
    hash.update(url.as_bytes());
    hash.update(source.as_bytes());
    hash.digest128()
}

/// Maps the entry, so a loaded unit stays part of the file.
///
/// For as long as the unit lives, the file must keep its bytes and its length. `filebuffer` hands the mapping out as a
/// plain slice, and the checksum is only looked at here: a write in place would change bytecode that counts as sound,
/// and reading behind a new end kills the process. [`write`] and [`clean`] keep to that. They make new files, rename
/// them over old ones and remove them, and a mapping holds on to the file it was made of. Only the entry's time is ever
/// set. Other programs of the user have to leave the directory alone, and what installs a package of units has to make
/// new files too.
fn map(path: &Path) -> Option<Bytes> {
    #[cfg(not(miri))]
    let bytes = FileBuffer::open(path).ok()?;
    #[cfg(miri)] // It has no shared mappings.
    let bytes = fs::read(path).ok()?;
    Some(Arc::new(bytes))
}

/// The unit, and whether its source may still be deflated.
fn entry(bytes: Bytes, key: u128) -> Option<(Unit, bool)> {
    let (header, body) = (*bytes).as_ref().split_at_checked(HEADER)?;
    let is_plain = header[..8] == PLAIN;
    if !is_plain && header[..8] != MAGIC
        || header[8..24] != key.to_le_bytes()
        || header[24..] != xxh3_64(body).to_le_bytes()
    {
        return None;
    }
    Some((Unit::open(bytes, HEADER)?, is_plain))
}

fn read(path: &Path, key: u128) -> Option<Unit> {
    let (unit, is_plain) = entry(map(path)?, key)?;
    if is_plain {
        PLAIN_ONES.lock().unwrap_or_else(PoisonError::into_inner).push((path.into(), key));
    }
    // The time of the last use, for `clean`. Not every time: it costs a write.
    let now = SystemTime::now();
    let used = fs::metadata(path).and_then(|m| m.modified());
    if used.is_ok_and(|used| now.duration_since(used).is_ok_and(|age| age > DAY)) {
        let _ = File::open(path).and_then(|f| f.set_modified(now));
    }
    Some(unit)
}

fn write(path: &Path, magic: [u8; 8], key: u128, body: &[u8]) -> io::Result<(u64, u64)> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut header = [0; HEADER];
    header[..8].copy_from_slice(&magic);
    header[8..24].copy_from_slice(&key.to_le_bytes());
    let sum = xxh3_64(body);
    header[24..].copy_from_slice(&sum.to_le_bytes());

    let own = format!("{}-{}.{TEMPORARY}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let temporary = path.with_extension(own);
    let mut options = File::options();
    options.write(true).create_new(true);
    let mut file = match options.open(&temporary) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            create_dir(path.parent().unwrap_or(Path::new(".")))?;
            options.open(&temporary)?
        }
        other => other?,
    };
    // Not synced: after a power cut the checksum tells.
    let done = file.write_all(&header).and_then(|()| file.write_all(body)).and_then(|()| {
        drop(file);
        fs::rename(&temporary, path)
    });
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    done.map(|()| ((HEADER + body.len()) as u64, sum))
}

fn create_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(all(test, not(miri)))]
mod tests {
    use super::*;

    /// Two processes that compile the same source at once both write its entry, and either may clean up meanwhile.
    #[test]
    fn an_entry_in_use_keeps_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let (url, source) = ("file:///a.qml", "import QtQml\nQtObject { property int a: 1 }");
        let first = load(url, source, dir.path()).unwrap();
        let bytes = first.bytes().to_vec();
        let key = key(url, source);
        let path = dir.path().join(format!("{key:032x}.{EXTENSION}"));
        // Whether it is replaced is up to the system.
        let _ = write(&path, PLAIN, key, &bytes);
        assert_eq!(load(url, source, dir.path()).unwrap().bytes(), bytes);
        clean(dir.path(), 0).unwrap();
        assert_eq!(first.bytes(), bytes);
        assert_eq!(load(url, source, dir.path()).unwrap().bytes(), bytes);
        let left = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.path());
        assert_eq!(left.collect::<Vec<_>>(), [path]);
    }
}
