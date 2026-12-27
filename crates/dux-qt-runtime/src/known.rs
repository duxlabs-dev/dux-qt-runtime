//! What the last start found out about a config, so that the next one need not find it out again: which files it
//! reaches, which of them are free of mistakes, and which were needed first.
//!
//! It holds only while no file and no folder has changed since, for this build of the runtime.

use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use xxhash_rust::xxh3::xxh3_64;

const EXTENSION: &str = "known";
/// A file that was written so shortly before it was read may be written again without its time telling.
pub const CERTAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });

/// Tells a version of a file from any other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    size: u64,
    modified: u128,
    /// On Unix when it, its name or its times last changed, which no program can set, and the file's number.
    changed: u128,
    number: u64,
    device: u64,
}

fn since_epoch(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos())
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        Self::new(&fs::metadata(path).ok()?)
    }

    pub(crate) fn new(meta: &Metadata) -> Option<Self> {
        let modified = since_epoch(meta.modified().ok()?);
        #[cfg(unix)]
        let (changed, number, device) = {
            use std::os::unix::fs::MetadataExt;
            let secs = u128::try_from(meta.ctime()).ok()?;
            (secs * 1_000_000_000 + u128::try_from(meta.ctime_nsec()).ok()?, meta.ino(), meta.dev())
        };
        #[cfg(not(unix))]
        let (changed, number, device) = (meta.created().map_or(0, since_epoch), 0, 0);
        Some(Self { size: meta.len(), modified, changed, number, device })
    }

    /// Whether a later change is sure to differ, for a file read after `time`.
    pub(crate) fn certain(&self, time: SystemTime) -> bool {
        self.modified.max(self.changed) + CERTAIN.as_nanos() < since_epoch(time)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Part of the config by its imports.
    File,
    /// Only asked for while the config ran.
    Asked,
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    /// Whose name ends in `.json` though that of the document doesn't.
    pub json: bool,
    /// `None` for what wasn't there.
    pub stamp: Option<Stamp>,
    pub hash: u64,
    pub path: PathBuf,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub items: Vec<Item>,
    /// The hashes of the urls of the documents without mistakes.
    pub checked: Vec<u64>,
    /// The documents that were needed, the first one first. Empty when that isn't known yet.
    pub needed: Vec<PathBuf>,
}

/// Where the documents are really read from.
pub fn file_of(path: &Path, json: bool) -> PathBuf {
    if json { format!("{}.json", path.display()).into() } else { path.to_owned() }
}

impl Item {
    pub fn holds(&self) -> bool {
        match self.stamp {
            Some(stamp) => Stamp::of(&file_of(&self.path, self.json)) == Some(stamp),
            None => !file_of(&self.path, false).exists() && !file_of(&self.path, true).exists(),
        }
    }
}

fn header(environment: &str) -> String {
    format!("known 2 {} {:016x}", env!("DUX_BUILD"), xxh3_64(environment.as_bytes()))
}

impl Known {
    pub fn place(cache: &Path, root: &Path) -> PathBuf {
        cache.join(format!("{:016x}.{EXTENSION}", xxh3_64(root.as_os_str().as_encoded_bytes())))
    }

    /// What was written there, if all of it still holds. `environment` is what else decides whether a document is
    /// free of mistakes.
    pub fn read(place: &Path, environment: &str) -> Option<Self> {
        let known = Self::parse(&fs::read_to_string(place).ok()?, environment)?;
        known.items.iter().all(Item::holds).then_some(known)
    }

    /// Fails if the files may change without anyone noticing: they were read after `time`.
    pub fn write(&self, place: &Path, environment: &str, time: SystemTime) -> io::Result<()> {
        if !self.items.iter().all(|i| i.stamp.is_none_or(|s| s.certain(time))) {
            return Err(io::Error::other("a file is too new"));
        }
        let text = self.print(environment).ok_or(io::ErrorKind::InvalidFilename)?;
        // A packaged application can get here without ever writing a local unit.
        if let Some(dir) = place.parent() {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(dir)?;
        }
        dux_services::replace::write(place, text.as_bytes()).map(drop)
    }

    fn print(&self, environment: &str) -> Option<String> {
        use std::fmt::Write;
        let line = |text: &str| (!text.contains(['\n', '\r'])).then_some(());
        let mut out = header(environment) + "\n";
        for Item { kind, json, stamp, hash, path } in &self.items {
            let path = path.to_str()?;
            line(path)?;
            let kind = match kind {
                Kind::File => 'f',
                Kind::Asked => 'a',
                Kind::Folder => 'd',
            };
            let Some(Stamp { size, modified, changed, number, device }) = stamp else {
                writeln!(out, "-{kind} {path}").ok()?;
                continue;
            };
            let json = u8::from(*json);
            writeln!(out, "{kind} {json} {hash} {size} {modified} {changed} {number} {device} {path}").ok()?;
        }
        for url in &self.checked {
            writeln!(out, "c {url}").ok()?;
        }
        for path in &self.needed {
            let path = path.to_str()?;
            line(path)?;
            writeln!(out, "n {path}").ok()?;
        }
        writeln!(out, "{:016x}", xxh3_64(out.as_bytes())).ok()?;
        Some(out)
    }

    fn parse(text: &str, environment: &str) -> Option<Self> {
        let body = text.get(..text.len().checked_sub(17)?)?;
        if text[body.len()..].trim_end() != format!("{:016x}", xxh3_64(body.as_bytes())) {
            return None;
        }
        let mut lines = body.lines();
        if lines.next()? != header(environment) {
            return None;
        }
        let mut known = Self::default();
        for line in lines {
            let (kind, rest) = line.split_once(' ')?;
            let (missing, kind) = kind.strip_prefix('-').map_or((false, kind), |kind| (true, kind));
            let kind = match kind {
                "c" => {
                    known.checked.push(rest.parse().ok()?);
                    continue;
                }
                "n" => {
                    known.needed.push(rest.into());
                    continue;
                }
                "f" => Kind::File,
                "a" => Kind::Asked,
                "d" => Kind::Folder,
                _ => return None,
            };
            if missing {
                known.items.push(Item { kind, json: false, stamp: None, hash: 0, path: rest.into() });
                continue;
            }
            let mut parts = rest.splitn(8, ' ');
            let json = parts.next()? == "1";
            let hash = parts.next()?.parse().ok()?;
            let stamp = Some(Stamp {
                size: parts.next()?.parse().ok()?,
                modified: parts.next()?.parse().ok()?,
                changed: parts.next()?.parse().ok()?,
                number: parts.next()?.parse().ok()?,
                device: parts.next()?.parse().ok()?,
            });
            known.items.push(Item { kind, json, stamp, hash, path: parts.next()?.into() });
        }
        Some(known)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_holds_until_something_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A b.qml");
        fs::write(&file, "QtObject {}").unwrap();
        let place = Known::place(dir.path(), &file);
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let absent = dir.path().join("Not there.qml");
        let item =
            |kind, path: &Path| Item { kind, json: false, stamp: Stamp::of(path), hash: 7, path: path.to_owned() };
        let known = Known {
            items: vec![
                item(Kind::File, &file),
                item(Kind::Folder, &sub),
                Item { hash: 0, ..item(Kind::Asked, &absent) },
            ],
            checked: vec![1, 23],
            needed: vec![file.clone()],
        };
        // Written just now, so it could change again unnoticed.
        assert!(known.write(&place, "", UNIX_EPOCH).is_err());
        let later = SystemTime::now() + Duration::from_secs(10);
        let write = || known.write(&place, "style", later).unwrap();
        write();
        assert_eq!(Known::read(&place, "style").as_ref(), Some(&known));
        assert_eq!(Known::read(&place, "other"), None);

        let text = fs::read_to_string(&place).unwrap();
        fs::write(&place, text.replace("c 23", "c 24")).unwrap();
        assert_eq!(Known::read(&place, "style"), None);
        fs::write(&place, "").unwrap();
        assert_eq!(Known::read(&place, "style"), None);

        for name in ["Not there.qml", "Not there.qml.json"] {
            write();
            assert!(Known::read(&place, "style").is_some());
            fs::write(dir.path().join(name), "").unwrap();
            assert_eq!(Known::read(&place, "style"), None);
            fs::remove_file(dir.path().join(name)).unwrap();
        }

        write();
        fs::write(sub.join("New.qml"), "").unwrap();
        assert_eq!(Known::read(&place, "style"), None);
    }

    /// Whatever an editor or a tool that keeps the times does.
    #[cfg(unix)]
    #[test]
    fn a_change_with_the_same_size_and_time_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A.qml");
        fs::write(&file, "one").unwrap();
        let before = Stamp::of(&file).unwrap();
        let time = fs::metadata(&file).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&file, "two").unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
        let after = Stamp::of(&file).unwrap();
        assert_eq!(before.modified, after.modified);
        assert_ne!(before, after);
    }
}
