//! Finds the icons below a directory, and notes all that the answer depends on: the directories that were read, and
//! those entries of others that lie on the way of a link.
//!
//! Each directory is read once, however many paths lead there, and links are followed by what was read of the
//! directories they lead through. Asking the system about each took most of the time: of the 360,000 entries that the
//! paths of Papirus-Dark reach, 190,000 are links.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::fs::{self, FileType, Metadata};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::super::theme::catalog::{hash, stamp_of};
use super::table::{Extension, Table};
use super::{DirectoryScores, ScanDirs};

/// Directories that link to each other are reachable by a factorial number of paths.
const MAX_WALKS_PER_LINK_TARGET: u32 = 32;
/// A directory that changed so shortly before it was read may change again without its time telling.
pub(super) const CERTAIN: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 2000 });
/// Images of a system can give all files the same time, near 1970, and a later image the same again.
const FIRST_TIME: Duration = Duration::from_secs(24 * 60 * 60);
/// So many files are asked for one by one in a directory that is not part of the walk before all of it is read.
#[cfg(unix)]
const MOST_ASKED: u32 = 16;
/// The system follows no more in one path.
#[cfg(unix)]
const MOST_LINKS: u32 = if cfg!(target_os = "linux") { 40 } else { 32 };

/// Something that has to be as it was for what was found to hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Dependency {
    pub(super) path: PathBuf,
    pub(super) state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// The stamp of a directory that was read.
    Read(u64),
    /// What an entry is, and where it leads if it is a link.
    Entry(u64),
}

impl Dependency {
    pub(super) fn holds(&self) -> bool {
        match self.state {
            State::Read(stamp) => fs::metadata(&self.path).and_then(|m| stamp_of(&m)).is_ok_and(|now| now == stamp),
            State::Entry(state) => Entry::of(&self.path).state() == state,
        }
    }
}

#[derive(Clone, Hash)]
enum Entry {
    Gone,
    File,
    Dir,
    Link(OsString),
}

impl Entry {
    fn of(path: &Path) -> Self {
        let kind = fs::symlink_metadata(path).map(|m| m.file_type());
        match kind {
            Ok(kind) if kind.is_symlink() => fs::read_link(path).map_or(Self::Gone, |to| Self::Link(to.into())),
            Ok(kind) if kind.is_dir() => Self::Dir,
            Ok(kind) if kind.is_file() => Self::File,
            _ => Self::Gone,
        }
    }

    fn state(&self) -> u64 {
        hash(self)
    }
}

/// What was found below one directory.
pub(super) struct Root {
    /// `None` if it isn't there.
    pub(super) canonical: Option<PathBuf>,
    pub(super) files: Table,
    /// Their numbers.
    pub(super) dependencies: Vec<u32>,
    /// Whether a change is sure to show in the dependencies.
    pub(super) certain: bool,
}

pub(super) struct Walk<'a> {
    dirs: &'a ScanDirs,
    cancelled: &'a dyn Fn() -> bool,
    started: SystemTime,
    pub(super) dependencies: Vec<Dependency>,
    /// The directories met so far, by the one path that has no links in it.
    places: Vec<Place>,
    numbers: HashMap<PathBuf, u32>,
    /// Whether the times of a file system tell of all changes, by the number of its device.
    #[cfg(target_os = "linux")]
    systems: HashMap<u64, bool>,
    /// Those looked at one by one, with the numbers of their dependencies.
    #[cfg(unix)]
    entries: HashMap<PathBuf, (u32, Entry)>,
}

#[derive(Default)]
struct Place {
    path: PathBuf,
    list: Option<Rc<List>>,
    icons: Option<Rc<Icons>>,
    #[cfg(unix)]
    asked: u32,
}

/// The entries of a directory in the order of their names. Those that aren't UTF-8 are left out.
struct List {
    /// `None` if the directory can't be relied on to tell of changes.
    dependency: Option<u32>,
    names: String,
    /// Where each name starts and ends.
    entries: Vec<(u32, u32, Listed)>,
}

#[derive(Clone, Copy)]
enum Listed {
    File,
    Dir,
    Link,
    Other,
}

impl List {
    fn name(&self, (start, end): (u32, u32)) -> &str {
        &self.names[start as usize..end as usize]
    }

    #[cfg(unix)]
    fn find(&self, name: &str) -> Option<Listed> {
        let at = self.entries.binary_search_by(|&(start, end, _)| self.name((start, end)).cmp(name));
        at.ok().map(|at| self.entries[at].2)
    }
}

/// What a list has for the index, once its links are followed.
struct Icons {
    list: Rc<List>,
    /// Where each name starts and ends, that of a file without its extension.
    items: Vec<(u32, u32, Item)>,
    dependencies: BTreeSet<u32>,
    certain: bool,
}

#[derive(Clone, Copy)]
enum Item {
    File(Extension),
    Dir { place: u32, linked: bool },
}

/// Where a link ends.
enum Target {
    File,
    Dir(u32),
    Nowhere,
}

/// What the links of a directory led through.
struct Reached {
    dependencies: BTreeSet<u32>,
    certain: bool,
    /// The place that the directory part of a target means from a place, and how many links were on the way. Most links
    /// of a directory go to the same few.
    #[cfg(unix)]
    entered: HashMap<(u32, Vec<u8>), Option<(u32, u32)>>,
}

impl Reached {
    fn depend(&mut self, list: &List) {
        match list.dependency {
            Some(number) => _ = self.dependencies.insert(number),
            None => self.certain = false,
        }
    }
}

/// What one root has so far.
struct Found<'a> {
    root: &'a str,
    recursive: bool,
    /// The paths of the directories.
    paths: Vec<String>,
    /// The score, the number of the path and the extension of the best file for each name.
    best: HashMap<Box<str>, (i64, u32, Extension)>,
    ancestors: Vec<u32>,
    link_walks: HashMap<u32, u32>,
    dependencies: BTreeSet<u32>,
    certain: bool,
}

/// Whether the times of the directories on a file system tell of all changes, by this computer's clock.
#[cfg(target_os = "linux")]
fn tells(path: &Path) -> bool {
    // A directory that overlayfs merges has the times of its top layer, whatever changes in the others.
    const OVERLAY: u32 = 0x794c_7630;
    const NFS: u32 = 0x6969;
    const SMB: u32 = 0x517b;
    const CIFS: u32 = 0xff53_4d42;
    const SMB2: u32 = 0xfe53_4d42;
    const FUSE: u32 = 0x6573_5546;
    let kind = rustix::fs::statfs(path).map(|system| system.f_type as u32);
    kind.is_ok_and(|kind| !matches!(kind, OVERLAY | NFS | SMB | CIFS | SMB2 | FUSE))
}

/// Whether a directory changed long enough ago for a later change to give it another stamp.
fn settled(meta: &Metadata, started: SystemTime) -> bool {
    let Some(modified) = meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()) else {
        return false;
    };
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt as _;
        let seconds = u64::try_from(meta.ctime()).unwrap_or(0);
        modified.max(Duration::new(seconds, meta.ctime_nsec() as u32))
    };
    #[cfg(not(unix))]
    let changed = modified;
    changed >= FIRST_TIME && started.duration_since(UNIX_EPOCH).is_ok_and(|now| changed + CERTAIN < now)
}

fn icon_file(file: &str) -> Option<(&str, Extension)> {
    let (name, extension) = file.rsplit_once('.').filter(|(name, _)| !name.is_empty())?;
    let extension = Extension::ALL.into_iter().find(|e| e.name() == extension)?;
    let fits = name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'));
    fits.then_some((name, extension))
}

impl<'a> Walk<'a> {
    /// `dependencies` are those that have numbers already.
    pub(super) fn new(dirs: &'a ScanDirs, cancelled: &'a dyn Fn() -> bool, dependencies: Vec<Dependency>) -> Self {
        Self {
            dirs,
            cancelled,
            started: SystemTime::now(),
            dependencies,
            places: Vec::new(),
            numbers: HashMap::new(),
            #[cfg(target_os = "linux")]
            systems: HashMap::new(),
            #[cfg(unix)]
            entries: HashMap::new(),
        }
    }

    /// Walks directories much like `find -L` does: links are followed, so a directory is scanned under the paths that
    /// reach it, up to a limit, and one that contains itself is skipped.
    pub(super) fn root(&mut self, root: &str, recursive: bool) -> Root {
        let mut found = Found {
            root,
            recursive,
            paths: Vec::new(),
            best: HashMap::new(),
            ancestors: Vec::new(),
            link_walks: HashMap::new(),
            dependencies: BTreeSet::new(),
            certain: true,
        };
        let canonical = Path::new(root).canonicalize().ok();
        if let Some(path) = &canonical {
            let place = self.place(path.clone());
            self.directory(&mut found, place, root, false);
        }
        let mut best: Vec<_> =
            found.best.iter().map(|(name, &(_, path, extension))| (&**name, path, extension)).collect();
        best.sort_unstable_by_key(|&(name, ..)| name);
        let files =
            best.into_iter().map(|(name, path, extension)| (name, path, &*found.paths[path as usize], extension));
        Root {
            canonical,
            files: Table::new(files),
            dependencies: found.dependencies.into_iter().collect(),
            certain: found.certain,
        }
    }

    fn directory(&mut self, found: &mut Found<'_>, place: u32, path: &str, linked: bool) {
        if (self.cancelled)() || found.ancestors.contains(&place) {
            return;
        }
        if linked {
            let walks = found.link_walks.entry(place).or_default();
            *walks += 1;
            if *walks > MAX_WALKS_PER_LINK_TARGET {
                return;
            }
        }
        found.ancestors.push(place);

        let icons = self.icons(place);
        found.dependencies.extend(&icons.dependencies);
        found.certain &= icons.certain;
        let directory = format!("{path}/");
        let scores = DirectoryScores::new(self.dirs, &directory, found.root);
        let number = found.paths.len() as u32;
        found.paths.push(directory);
        for &(start, end, item) in &icons.items {
            let name = icons.list.name((start, end));
            match item {
                Item::File(Extension::Xpm) if found.recursive => {}
                Item::File(extension) => {
                    let score = scores.of(name, extension);
                    match found.best.get_mut(name) {
                        Some(best) if score > best.0 => *best = (score, number, extension),
                        Some(_) => {}
                        None => _ = found.best.insert(name.into(), (score, number, extension)),
                    }
                }
                Item::Dir { place, linked } if found.recursive => {
                    self.directory(found, place, &format!("{path}/{name}"), linked);
                }
                Item::Dir { .. } => {}
            }
        }
        found.ancestors.pop();
    }

    fn place(&mut self, path: PathBuf) -> u32 {
        if let Some(&number) = self.numbers.get(&path) {
            return number;
        }
        let number = self.places.len() as u32;
        self.places.push(Place { path: path.clone(), ..Place::default() });
        self.numbers.insert(path, number);
        number
    }

    fn depends(&mut self, path: PathBuf, state: State) -> u32 {
        self.dependencies.push(Dependency { path, state });
        self.dependencies.len() as u32 - 1
    }

    fn list(&mut self, place: u32) -> Rc<List> {
        if let Some(list) = &self.places[place as usize].list {
            return list.clone();
        }
        let path = self.places[place as usize].path.clone();
        // Before it is read, so that a change from here on makes a difference.
        let meta = fs::metadata(&path).ok().filter(|meta| settled(meta, self.started));
        #[cfg(target_os = "linux")]
        let meta = meta.filter(|meta| {
            let device = std::os::unix::fs::MetadataExt::dev(meta);
            *self.systems.entry(device).or_insert_with(|| tells(&path))
        });
        let mut stamp = meta.and_then(|meta| stamp_of(&meta).ok());

        let mut names = String::new();
        let mut entries = Vec::new();
        let listed = |kind: FileType| match () {
            () if kind.is_symlink() => Listed::Link,
            () if kind.is_dir() => Listed::Dir,
            () if kind.is_file() => Listed::File,
            () => Listed::Other,
        };
        match fs::read_dir(&path) {
            Ok(all) => {
                for entry in all {
                    let Ok((name, kind)) = entry.and_then(|entry| Ok((entry.file_name(), entry.file_type()?))) else {
                        stamp = None;
                        continue;
                    };
                    let Some(name) = name.to_str() else { continue };
                    let start = names.len() as u32;
                    names.push_str(name);
                    entries.push((start, names.len() as u32, listed(kind)));
                }
            }
            // Whether it may be read is not only up to the directory.
            Err(_) => stamp = None,
        }
        let name = |&(start, end, _): &(u32, u32, Listed)| &names[start as usize..end as usize];
        entries.sort_unstable_by(|a, b| name(a).cmp(name(b)));

        let dependency = stamp.map(|stamp| self.depends(path, State::Read(stamp)));
        let list = Rc::new(List { dependency, names, entries });
        self.places[place as usize].list = Some(list.clone());
        list
    }

    fn icons(&mut self, place: u32) -> Rc<Icons> {
        if let Some(icons) = &self.places[place as usize].icons {
            return icons.clone();
        }
        let list = self.list(place);
        let mut reached = Reached {
            dependencies: BTreeSet::new(),
            certain: true,
            #[cfg(unix)]
            entered: HashMap::new(),
        };
        reached.depend(&list);
        let mut items = Vec::new();
        for &(start, end, kind) in &list.entries {
            let name = list.name((start, end));
            let target = match kind {
                Listed::File => Target::File,
                Listed::Dir => Target::Dir(self.place(self.places[place as usize].path.join(name))),
                Listed::Link => self.follow(&mut reached, place, name),
                Listed::Other => Target::Nowhere,
            };
            match target {
                Target::File => {
                    if let Some((name, extension)) = icon_file(name) {
                        items.push((start, start + name.len() as u32, Item::File(extension)));
                    }
                }
                Target::Dir(place) => {
                    items.push((start, end, Item::Dir { place, linked: matches!(kind, Listed::Link) }));
                }
                Target::Nowhere => {}
            }
        }
        let Reached { dependencies, certain, .. } = reached;
        let icons = Rc::new(Icons { list, items, dependencies, certain });
        self.places[place as usize].icons = Some(icons.clone());
        icons
    }

    /// Asks the system where a path ends, which doesn't tell what that depends on.
    fn ask(&mut self, reached: &mut Reached, path: &Path) -> Target {
        reached.certain = false;
        match fs::metadata(path) {
            Ok(meta) if meta.is_file() => Target::File,
            Ok(meta) if meta.is_dir() => {
                path.canonicalize().map_or(Target::Nowhere, |path| Target::Dir(self.place(path)))
            }
            _ => Target::Nowhere,
        }
    }

    #[cfg(not(unix))]
    fn follow(&mut self, reached: &mut Reached, place: u32, name: &str) -> Target {
        let path = self.places[place as usize].path.join(name);
        self.ask(reached, &path)
    }
}

#[cfg(unix)]
mod links {
    use std::ffi::OsStr;
    use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};

    use super::*;

    enum Step {
        To(Target),
        Link(OsString),
    }

    impl Walk<'_> {
        /// Where a link in a directory ends.
        pub(super) fn follow(&mut self, reached: &mut Reached, mut place: u32, name: &str) -> Target {
            let Ok(target) = fs::read_link(self.places[place as usize].path.join(name)) else {
                reached.certain = false;
                return Target::Nowhere;
            };
            let mut target = target.into_os_string().into_vec();
            let mut links = 1;
            loop {
                let split = target.iter().rposition(|&b| b == b'/').map_or(0, |at| at + 1);
                let (dir, name) = match &target[split..] {
                    // The whole of it is a directory.
                    b"" | b"." | b".." => (&target[..], &[][..]),
                    name => (&target[..split], name),
                };
                if !dir.is_empty() {
                    let key = (place, dir.to_vec());
                    let entered = match reached.entered.get(&key) {
                        Some(&known) => known,
                        None => {
                            let entered = self.enter(reached, place, dir);
                            reached.entered.insert(key, entered);
                            entered
                        }
                    };
                    let Some((inner, more)) = entered else { return Target::Nowhere };
                    place = inner;
                    links += more;
                }
                if links > MOST_LINKS {
                    return Target::Nowhere;
                }
                if name.is_empty() {
                    return Target::Dir(place);
                }
                match self.step(reached, place, OsStr::from_bytes(name), true) {
                    Step::To(end) => return end,
                    Step::Link(next) => target = next.into_vec(),
                }
                links += 1;
                if links > MOST_LINKS {
                    return Target::Nowhere;
                }
            }
        }

        /// The place that a path of directories means, and how many links were on the way.
        fn enter(&mut self, reached: &mut Reached, mut place: u32, path: &[u8]) -> Option<(u32, u32)> {
            let mut links = 0;
            let mut rest = Vec::new();
            let add = |rest: &mut Vec<Vec<u8>>, path: &[u8], place: &mut u32, own: &mut Self| {
                if path.starts_with(b"/") {
                    *place = own.place("/".into());
                }
                rest.extend(path.split(|&b| b == b'/').rev().map(<[u8]>::to_vec));
            };
            add(&mut rest, path, &mut place, self);
            while let Some(name) = rest.pop() {
                match &name[..] {
                    b"" | b"." => {}
                    b".." => {
                        if let Some(parent) = self.places[place as usize].path.parent() {
                            place = self.place(parent.to_owned());
                        }
                    }
                    name => match self.step(reached, place, OsStr::from_bytes(name), false) {
                        Step::To(Target::Dir(inner)) => place = inner,
                        Step::To(_) => return None,
                        Step::Link(target) => {
                            links += 1;
                            if links > MOST_LINKS {
                                return None;
                            }
                            add(&mut rest, target.as_bytes(), &mut place, self);
                        }
                    },
                }
            }
            Some((place, links))
        }

        /// Counts the names that a directory was asked for, and whether they are so many that reading all of it is less
        /// work.
        fn asked_often(&mut self, place: u32, name: &OsStr) -> bool {
            let own = &mut self.places[place as usize];
            // The stores of Nix and Guix are huge, and change all the time.
            if [Path::new("/nix/store"), Path::new("/gnu/store")].contains(&&*own.path)
                || self.entries.contains_key(&own.path.join(name))
            {
                return false;
            }
            own.asked += 1;
            own.asked > MOST_ASKED
        }

        /// What a name in a directory stands for.
        fn step(&mut self, reached: &mut Reached, place: u32, name: &OsStr, last: bool) -> Step {
            // Not one that is only on the way.
            let read = self.places[place as usize].list.is_some() || (last && self.asked_often(place, name));
            if read && let Some(text) = name.to_str() {
                let list = self.list(place);
                reached.depend(&list);
                let path = |own: &Self| own.places[place as usize].path.join(name);
                return match list.find(text) {
                    Some(Listed::File) => Step::To(Target::File),
                    Some(Listed::Dir) => Step::To(Target::Dir(self.place(path(self)))),
                    Some(Listed::Link) => match fs::read_link(path(self)) {
                        Ok(target) => Step::Link(target.into()),
                        Err(_) => {
                            reached.certain = false;
                            Step::To(Target::Nowhere)
                        }
                    },
                    Some(Listed::Other) => Step::To(Target::Nowhere),
                    None => {
                        let path = path(self);
                        match fs::symlink_metadata(&path) {
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Step::To(Target::Nowhere),
                            // Some file systems find a name in another case, too.
                            _ => Step::To(self.ask(reached, &path)),
                        }
                    }
                };
            }
            let path = self.places[place as usize].path.join(name);
            let (number, entry) = match self.entries.get(&path) {
                Some(known) => known.clone(),
                None => {
                    let entry = Entry::of(&path);
                    let number = self.depends(path.clone(), State::Entry(entry.state()));
                    self.entries.insert(path.clone(), (number, entry.clone()));
                    (number, entry)
                }
            };
            reached.dependencies.insert(number);
            match entry {
                Entry::Gone => Step::To(Target::Nowhere),
                Entry::File => Step::To(Target::File),
                Entry::Dir => Step::To(Target::Dir(self.place(path))),
                Entry::Link(target) => Step::Link(target),
            }
        }
    }
}
