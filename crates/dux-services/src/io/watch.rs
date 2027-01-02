//! Watches files and directories with one watcher of the system for all of them.
//!
//! Only what a path leads to is watched, and the nearest directory above it while it is missing: the directories above
//! are often ones like the home directory, where something changes all the time.

#[cfg(any(test, not(target_os = "linux")))]
mod gather;
#[cfg(target_os = "linux")]
mod poll;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::Io;
#[cfg(target_os = "linux")]
pub use backend::use_watcher;
use backend::{Backend, Key};

type Changed = Arc<dyn Fn() + Send + Sync>;

/// What counts as a change of a directory. Of a file, everything does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interest {
    /// A file that appears, goes away or gets other attributes, but not what is written to it. The same as Qt's
    /// QFileSystemWatcher. Windows doesn't say which of these a change was, so there writes are told as well.
    Names,
    /// A file that appears, goes away or was written, once it is closed.
    Entries,
    /// Also what happens to its files while they are written, and to their attributes.
    Contents,
}

/// Ends the watch when dropped.
#[must_use]
pub struct Watch {
    id: u64,
    watches: Arc<Watches>,
    /// Without it, nobody would wait for changes.
    _io: Io,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let mut table = self.watches.table();
        if let Some(target) = table.targets.remove(&self.id) {
            table.disarm(&self.watches.backend, target.armed);
        }
    }
}

pub(super) struct Watches {
    backend: Backend,
    table: Mutex<Table>,
}

#[derive(Default)]
struct Table {
    targets: BTreeMap<u64, Target>,
    /// How many times each is armed.
    uses: BTreeMap<Key, usize>,
    next: u64,
}

struct Target {
    path: PathBuf,
    interest: Interest,
    exists: bool,
    /// What the path led to when it was armed.
    file: Option<File>,
    armed: Vec<(Key, Role)>,
    changed: Changed,
}

/// Why something is armed for a target.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Role {
    Itself,
    /// The directory in which this name leads to the target.
    Above(OsString),
}

/// What the system says of something that is armed.
struct Event {
    key: Key,
    /// The entry of a directory that it is about.
    name: Option<OsString>,
    /// The path may lead to something else by now, or to nothing.
    moved: bool,
    /// Only what is in the file changed, not its name or attributes.
    written: bool,
}

impl Watches {
    pub fn start(io: &Io) -> io::Result<Arc<Self>> {
        backend::start(io, |backend| Self { backend, table: Mutex::default() })
    }

    pub fn add(self: &Arc<Self>, io: &Io, path: &Path, interest: Interest, changed: Changed) -> io::Result<Watch> {
        let path = std::path::absolute(path)?;
        let mut table = self.table();
        let (armed, exists) = table.arm(&self.backend, &path, interest)?;
        let id = table.next;
        table.next += 1;
        let file = file(&path);
        table.targets.insert(id, Target { path, interest, exists, file, armed, changed });
        Ok(Watch { id, watches: self.clone(), _io: io.clone() })
    }

    /// Watches everything anew with another watcher.
    #[cfg(target_os = "linux")]
    fn arm_again(&self, change: impl FnOnce()) {
        let mut table = self.table();
        change();
        table.uses.clear();
        let mut targets = std::mem::take(&mut table.targets);
        for target in targets.values_mut() {
            let armed = table.arm(&self.backend, &target.path, target.interest);
            (target.armed, target.exists) = armed.unwrap_or((Vec::new(), target.exists));
        }
        table.targets = targets;
    }

    fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells whoever is concerned. Without events, some were lost, and that is everyone.
    fn tell(&self, events: Option<&[Event]>) {
        let mut table = self.table();
        let mut concerned = Vec::new();
        let mut moved = Vec::new();
        for (id, target) in &table.targets {
            let (mut any, mut again) = (events.is_none(), events.is_none());
            for event in events.unwrap_or_default() {
                for (_, role) in target.armed.iter().filter(|(key, _)| *key == event.key) {
                    match role {
                        // Others may watch the same directory for more.
                        Role::Itself if event.written && event.name.is_some() => {
                            any |= target.interest != Interest::Names
                        }
                        Role::Itself => any = true,
                        Role::Above(name) => again |= event.name.as_ref() == Some(name),
                    }
                    again |= event.moved && event.name.is_none();
                }
            }
            if again {
                moved.push(*id);
            } else if any {
                concerned.push(target.changed.clone());
            }
        }
        for id in moved {
            let Some(target) = table.targets.get(&id) else { continue };
            let (path, interest, existed) = (target.path.clone(), target.interest, target.exists);
            let armed = table.arm(&self.backend, &path, interest);
            let Some(target) = table.targets.get_mut(&id) else { continue };
            target.exists = armed.as_ref().map_or_else(|_| path.exists(), |(_, exists)| *exists);
            if target.exists || existed {
                concerned.push(target.changed.clone());
            }
            // A folder that may not be read any more keeps the watch it has, which tells when it may again. Not so if
            // the path leads to another one by now: then there is none until its owner asks for one.
            let now = file(&target.path);
            let armed = match armed {
                Ok((armed, _)) => armed,
                Err(_) if now.is_some() && now == target.file => continue,
                Err(_) => Vec::new(),
            };
            target.file = now;
            let old = std::mem::replace(&mut target.armed, armed);
            table.disarm(&self.backend, old);
        }
        drop(table);
        concerned.iter().for_each(|changed| changed());
    }
}

impl Table {
    /// Watches whatever tells of changes of a path, and says whether there is something at it.
    fn arm(&mut self, backend: &Backend, path: &Path, interest: Interest) -> io::Result<(Vec<(Key, Role)>, bool)> {
        let mut armed = Vec::new();
        let mut one = |table: &mut Self, path: &Path, interest, role| {
            let key = backend.arm(path, interest)?;
            *table.uses.entry(key.clone()).or_default() += 1;
            armed.push((key, role));
            io::Result::Ok(())
        };
        // Something can come and go between looking and watching, so look again. It ends when nothing does.
        let result = loop {
            let link = path.symlink_metadata().is_ok_and(|meta| meta.is_symlink());
            // A link that is replaced doesn't change what it leads to.
            if link
                && let (Some(parent), Some(name)) = (path.parent(), path.file_name())
                && let Err(error) = one(self, parent, None, Role::Above(name.to_owned()))
            {
                break Err(error);
            }
            match one(self, path, Some(interest), Role::Itself) {
                Ok(()) => break Ok(true),
                Err(error) if !is_missing(&error) => break Err(error),
                Err(_) if link => break Ok(false),
                Err(_) => {}
            }
            let above = path.ancestors().zip(path.ancestors().skip(1)).find(|(_, above)| above.is_dir());
            let Some((below, above)) = above else { break Ok(false) };
            let Some(name) = below.file_name() else { break Ok(false) };
            match one(self, above, None, Role::Above(name.to_owned())) {
                Ok(()) if below.symlink_metadata().is_err() => break Ok(false),
                // A file or a dangling link stands where a folder has to come.
                Ok(()) if below != path && !below.is_dir() => break Ok(false),
                Err(error) if !is_missing(&error) => break Err(error),
                _ => {}
            }
        };
        match result {
            Ok(exists) => Ok((armed, exists)),
            Err(error) => {
                self.disarm(backend, armed);
                Err(error)
            }
        }
    }

    fn disarm(&mut self, backend: &Backend, armed: Vec<(Key, Role)>) {
        for (key, _) in armed {
            if let Some(uses) = self.uses.get_mut(&key) {
                *uses -= 1;
                if *uses == 0 {
                    self.uses.remove(&key);
                    backend.disarm(&key);
                }
            }
        }
    }
}

/// The device and the number of a file.
type File = (u64, u64);

#[cfg(unix)]
fn file(path: &Path) -> Option<File> {
    use std::os::unix::fs::MetadataExt;
    path.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

/// Without such a number, a watch is not kept.
#[cfg(not(unix))]
fn file(_: &Path) -> Option<File> {
    None
}

fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

#[cfg(target_os = "linux")]
mod backend {
    use std::ffi::OsStr;
    use std::io;
    use std::mem::MaybeUninit;
    use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::{Arc, Mutex, OnceLock, PoisonError};
    use std::time::Instant;

    use rustix::fs::inotify::{CreateFlags, ReadFlags, Reader, WatchFlags, add_watch, init, remove_watch};
    use rustix::io::Errno;

    use super::super::{Io, Source};
    use super::poll::{EVERY, Looks};
    use super::{Event, Interest, Watches};

    pub struct Backend {
        system: OnceLock<OwnedFd>,
        /// Until the system has a watcher to give.
        looks: Looks,
        ask: fn() -> io::Result<OwnedFd>,
    }

    /// The system gives the same number for the same file, and never one again.
    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Key(pub i32);

    pub fn start(io: &Io, make: impl FnOnce(Backend) -> Watches) -> io::Result<Arc<Watches>> {
        start_with(io, ask, make)
    }

    static GIVEN: Mutex<Option<OwnedFd>> = Mutex::new(None);

    /// Gives this process the system's watcher where it may not ask for one itself. For the first that watches something.
    pub fn use_watcher(watcher: OwnedFd) {
        GIVEN.lock().unwrap_or_else(PoisonError::into_inner).replace(watcher);
    }

    pub fn ask() -> io::Result<OwnedFd> {
        let given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner).take();
        given.map_or_else(|| Ok(init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?), Ok)
    }

    pub fn start_with(
        io: &Io,
        ask: fn() -> io::Result<OwnedFd>,
        make: impl FnOnce(Backend) -> Watches,
    ) -> io::Result<Arc<Watches>> {
        let system = match ask() {
            Ok(system) => system.into(),
            // Many systems give a user 128 for all programs together.
            Err(error) if matches!(Errno::from_io_error(&error), Some(Errno::MFILE | Errno::NFILE)) => OnceLock::new(),
            Err(error) => return Err(error),
        };
        let watches = Arc::new(make(Backend { system, looks: Looks::default(), ask }));
        let source = Changes { watches: watches.clone(), next: Instant::now() + EVERY };
        io.add(move || source)?;
        Ok(watches)
    }

    impl Backend {
        /// Without an interest, only its names matter.
        pub fn arm(&self, path: &Path, interest: Option<Interest>) -> io::Result<Key> {
            let Some(system) = self.system.get() else { return self.looks.arm(path, interest) };
            let entries = WatchFlags::CREATE | WatchFlags::DELETE | WatchFlags::MOVE;
            let contents = WatchFlags::MODIFY | WatchFlags::ATTRIB;
            let flags = match interest {
                None => entries | WatchFlags::ONLYDIR,
                Some(Interest::Names) if path.is_dir() => entries | WatchFlags::ATTRIB,
                Some(Interest::Entries) if path.is_dir() => entries | WatchFlags::CLOSE_WRITE,
                Some(_) => entries | contents | WatchFlags::CLOSE_WRITE,
            };
            // Another target may need more of the same file.
            let flags = flags | WatchFlags::DELETE_SELF | WatchFlags::MOVE_SELF | WatchFlags::MASK_ADD;
            Ok(Key(add_watch(system, path, flags)?))
        }

        pub fn disarm(&self, key: &Key) {
            match self.system.get() {
                // It is gone already if the file is.
                Some(system) => _ = remove_watch(system, key.0),
                None => self.looks.disarm(key),
            }
        }
    }

    #[cfg(test)]
    impl Backend {
        pub fn looking(&self) -> bool {
            self.system.get().is_none()
        }
    }

    struct Changes {
        watches: Arc<Watches>,
        next: Instant,
    }

    impl Changes {
        fn look(&mut self) {
            let backend = &self.watches.backend;
            if let Ok(system) = (backend.ask)() {
                self.watches.arm_again(|| _ = backend.system.set(system));
            }
            // After a change of watchers once more, for what happened in between.
            let events = backend.looks.look();
            if backend.system.get().is_some() {
                backend.looks.forget();
                if !events.is_empty() {
                    self.watches.tell(None);
                }
            } else if !events.is_empty() {
                self.watches.tell(Some(&events));
            }
            self.next = Instant::now() + EVERY;
        }
    }

    impl Source for Changes {
        fn descriptor(&self) -> Option<BorrowedFd<'_>> {
            self.watches.backend.system.get().map(|system| system.as_fd())
        }

        fn due(&self) -> Option<Instant> {
            self.watches.backend.system.get().is_none().then_some(self.next)
        }

        fn run(&mut self, _ready: bool) -> bool {
            let Some(system) = self.watches.backend.system.get() else {
                self.look();
                return true;
            };
            let mut buffer = [MaybeUninit::uninit(); 4096];
            let mut reader = Reader::new(system, &mut buffer);
            let mut events = Vec::new();
            let mut lost = false;
            while let Ok(event) = reader.next() {
                let flags = event.events();
                lost |= flags.contains(ReadFlags::QUEUE_OVERFLOW);
                let name = event.file_name().map(|name| OsStr::from_bytes(name.to_bytes()).to_owned());
                // A file that others still have open only loses a name, which is an attribute.
                let moved = ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT | ReadFlags::ATTRIB;
                // One event can tell of both, as for a truncated file that loses its set-user-ID bit.
                let written = (ReadFlags::MODIFY | ReadFlags::CLOSE_WRITE).contains(flags - ReadFlags::ISDIR);
                // Of a watch that was just removed.
                if flags != ReadFlags::IGNORED {
                    events.push(Event { key: Key(event.wd()), name, moved: flags.intersects(moved), written });
                }
            }
            if lost || !events.is_empty() {
                self.watches.tell((!lost).then_some(&events));
            }
            true
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod backend {
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, OnceLock, Weak};

    use notify::{
        Config, ErrorKind, EventKind, EventKindMask, PathOp, RecommendedWatcher, RecursiveMode, WatchPathConfig,
        Watcher, event::ModifyKind,
    };

    use super::super::Io;
    use super::gather::{Change, Gather, System};
    use super::{Event, Interest, Watches};

    pub struct Backend(Arc<Gather<RecommendedWatcher>>);

    pub type Key = PathBuf;

    pub fn start(io: &Io, make: impl FnOnce(Backend) -> Watches) -> io::Result<Arc<Watches>> {
        let shared = Arc::downgrade(&io.0);
        let told = Arc::new(OnceLock::<Weak<Watches>>::new());
        let watches = told.clone();
        // Not told from here: the watcher waits for its thread while it takes other paths.
        let tell = Arc::new(move |events: Option<Vec<Event>>| {
            let Some(io) = shared.upgrade() else { return };
            let watches = watches.clone();
            _ = Io(io).run(move || {
                if let Some(watches) = watches.get().and_then(Weak::upgrade) {
                    watches.tell(events.as_deref());
                }
            });
        });
        let late = tell.clone();
        let handler = move |event: notify::Result<notify::Event>| {
            tell(event.ok().filter(|event| !event.need_rescan()).map(|event| read(&event)));
        };
        let kinds = EventKindMask::CORE | EventKindMask::ACCESS_CLOSE;
        let watcher = RecommendedWatcher::new(handler, Config::default().with_event_kinds(kinds)).map_err(convert)?;
        let gather = Gather::new(watcher, move |paths| {
            late(Some(paths.into_iter().map(|key| Event { key, name: None, moved: true, written: false }).collect()));
        });
        let watches = Arc::new(make(Backend(gather)));
        _ = told.set(Arc::downgrade(&watches));
        Ok(watches)
    }

    fn read(event: &notify::Event) -> Vec<Event> {
        let moved = matches!(event.kind, EventKind::Remove(_) | EventKind::Modify(_) | EventKind::Any);
        let written = matches!(event.kind, EventKind::Modify(ModifyKind::Data(_)) | EventKind::Access(_));
        let of = |path: &PathBuf| {
            let itself = Event { key: path.clone(), name: None, moved, written };
            let above = path.parent().zip(path.file_name());
            let above =
                above.map(|(dir, name)| Event { key: dir.into(), name: Some(name.into()), moved: false, written });
            [Some(itself), above]
        };
        event.paths.iter().flat_map(of).flatten().collect()
    }

    fn convert(error: notify::Error) -> io::Error {
        match error.kind {
            ErrorKind::Io(error) => error,
            ErrorKind::PathNotFound => io::ErrorKind::NotFound.into(),
            _ => io::Error::other(error),
        }
    }

    impl System for RecommendedWatcher {
        fn change(&mut self, changes: Vec<Change>) -> Vec<PathBuf> {
            let all: Vec<_> = changes.iter().filter(|(_, watch)| *watch).map(|(path, _)| path.clone()).collect();
            let op = |(path, watch)| match watch {
                true => PathOp::Watch(path, WatchPathConfig::new(RecursiveMode::NonRecursive)),
                false => PathOp::Unwatch(path),
            };
            let mut ops: Vec<_> = changes.into_iter().map(op).collect();
            let mut refused = Vec::new();
            // It stops at each that fails.
            while let Err(error) = self.update_paths(ops) {
                match error.origin {
                    Some(PathOp::Watch(path, _)) => refused.push(path),
                    // None are watched if it doesn't start.
                    None => return all,
                    Some(_) => {}
                }
                ops = error.remaining;
            }
            refused
        }
    }

    impl Backend {
        /// Watched from some milliseconds later on, but what happens until then is told as well.
        pub fn arm(&self, path: &Path, interest: Option<Interest>) -> io::Result<Key> {
            path.metadata()?;
            // FSEvents tells of real paths, and a link may lead elsewhere by the time its watch ends.
            let path = if cfg!(target_vendor = "apple") { path.canonicalize()? } else { path.to_owned() };
            self.0.watch(path.clone(), !matches!(interest, None | Some(Interest::Names)));
            Ok(path)
        }

        pub fn disarm(&self, key: &Key) {
            self.0.unwatch(key.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    use super::*;

    pub(super) struct Dir(pub(super) PathBuf);

    impl Dir {
        pub(super) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("dux-watch-{name}-{}", std::process::id()));
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir.canonicalize().unwrap())
        }

        pub(super) fn write(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// With the system's watcher, and without where that is possible.
    fn each(test: impl Fn(Io)) {
        test(Io::default());
        #[cfg(target_os = "linux")]
        {
            let io = Io::default();
            without_system(&io, || Err(rustix::io::Errno::MFILE.into()));
            test(io);
        }
    }

    #[cfg(target_os = "linux")]
    fn without_system(io: &Io, ask: fn() -> io::Result<std::os::fd::OwnedFd>) {
        let watches = backend::start_with(io, ask, |backend| Watches { backend, table: Mutex::default() }).unwrap();
        assert!(io.0.watches.set(watches).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_system_that_has_a_watcher_again() {
        use rustix::fs::inotify::{CreateFlags, init};
        use std::sync::atomic::{AtomicBool, Ordering};

        static LEFT: AtomicBool = AtomicBool::new(false);
        let io = Io::default();
        without_system(&io, || match LEFT.load(Ordering::Relaxed) {
            true => Ok(init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?),
            false => Err(rustix::io::Errno::MFILE.into()),
        });
        let dir = Dir::new("again");
        dir.write("a", "1");
        let (_file, a) = watch(&io, &dir.0.join("a"), Interest::Entries);
        let (gone, _) = watch(&io, &dir.0.join("a"), Interest::Contents);
        let (_missing, b) = watch(&io, &dir.0.join("d/b"), Interest::Entries);
        let watches = io.0.watches.get().unwrap();
        assert!(watches.backend.looking());
        LEFT.store(true, Ordering::Relaxed);
        // Written while it changes over.
        for i in 0..40 {
            dir.write("a", &"x".repeat(i));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(changed(&a) && !watches.backend.looking());
        assert!(quiet(&a) && quiet(&b), "nothing is told without a change");
        drop(gone);
        dir.write("a", "3");
        assert!(changed(&a));
        dir.write("d/b", "1");
        assert!(changed(&b));
    }

    fn watch(io: &Io, path: &Path, interest: Interest) -> (Watch, Receiver<()>) {
        let (sender, changes) = channel();
        (io.watch(path, interest, move || _ = sender.send(())).unwrap(), changes)
    }

    fn changed(changes: &Receiver<()>) -> bool {
        let any = changes.recv_timeout(Duration::from_secs(5)).is_ok();
        // A loaded Mac tells of one change several times, the last well after the first.
        while changes.recv_timeout(Duration::from_millis(200)).is_ok() {}
        any
    }

    fn quiet(changes: &Receiver<()>) -> bool {
        changes.recv_timeout(Duration::from_millis(150)).is_err()
    }

    #[test]
    fn a_file_that_is_replaced_and_removed() {
        each(|io| {
            let dir = Dir::new("file");
            dir.write("a", "1");
            dir.write("other", "1");
            let (watch, changes) = watch(&io, &dir.0.join("a"), Interest::Entries);
            dir.write("a", "2");
            assert!(changed(&changes));
            for text in ["3", "4"] {
                dir.write("new", text);
                std::fs::rename(dir.0.join("new"), dir.0.join("a")).unwrap();
                assert!(changed(&changes));
                dir.write("a", "in place");
                assert!(changed(&changes));
            }
            // What happens next to it is of no concern.
            dir.write("other", "2");
            dir.write("another", "2");
            assert!(quiet(&changes));

            std::fs::remove_file(dir.0.join("a")).unwrap();
            assert!(changed(&changes));
            dir.write("another", "3");
            assert!(quiet(&changes));
            dir.write("a", "back");
            assert!(changed(&changes));
            dir.write("a", "again");
            assert!(changed(&changes));
            drop(watch);
            dir.write("a", "unseen");
            assert!(changes.recv().is_err());
        });
    }

    #[test]
    fn a_path_whose_directories_are_missing() {
        each(|io| {
            let dir = Dir::new("missing");
            let (_watch, changes) = watch(&io, &dir.0.join("a/b/c"), Interest::Entries);
            std::fs::create_dir(dir.0.join("a")).unwrap();
            dir.write("a/x", "");
            dir.write("x/b/c", "");
            assert!(quiet(&changes));
            dir.write("a/b/c", "1");
            assert!(changed(&changes));
            std::fs::remove_dir_all(dir.0.join("a")).unwrap();
            assert!(changed(&changes));
            std::fs::rename(dir.0.join("x"), dir.0.join("a")).unwrap();
            assert!(changed(&changes));
            dir.write("a/b/c", "2");
            assert!(changed(&changes));
        });
    }

    #[test]
    fn entries_of_a_directory() {
        each(|io| {
            let dir = Dir::new("entries");
            let path = dir.0.join("d");
            std::fs::create_dir(&path).unwrap();
            let (_first, changes) = watch(&io, &path, Interest::Entries);
            let (second, more) = watch(&io, &path, Interest::Contents);
            let (_third, names) = watch(&io, &path, Interest::Names);
            for change in [0, 1, 2] {
                match change {
                    0 => dir.write("d/a", "1"),
                    1 => std::fs::rename(path.join("a"), path.join("b")).unwrap(),
                    _ => std::fs::remove_file(path.join("b")).unwrap(),
                }
                assert!(changed(&changes) && changed(&more) && changed(&names), "{change}");
            }
            drop(second);
            dir.write("d/c", "1");
            assert!(changed(&changes));
            dir.write("e", "");
            assert!(quiet(&changes));
            if cfg!(windows) && Path::new(r"C:\windows\system32\winecfg.exe").exists() {
                eprintln!("the rest is skipped: Wine never ends a ReadDirectoryChangesW whose directory is deleted");
                return;
            }
            std::fs::remove_dir_all(&path).unwrap();
            assert!(changed(&changes));
            dir.write("d/f", "");
            assert!(changed(&changes));
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_and_attributes_of_a_directory() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path, mode| std::fs::set_permissions(path, PermissionsExt::from_mode(mode)).unwrap();
        let io = Io::default();
        let dir = Dir::new("names");
        dir.write("d/a", "1");
        let path = dir.0.join("d");
        let (_watch, changes) = watch(&io, &path, Interest::Names);
        // The system has one watch for both, which tells of what either wants. The first is told first.
        let (_other, more) = watch(&io, &path, Interest::Contents);
        dir.write("d/a", "2");
        more.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(changes.try_recv().is_err());
        mode(&path.join("a"), 0o600);
        assert!(changed(&changes));
        mode(&path, 0o000);
        assert!(changed(&changes));
        mode(&path, 0o755);
        assert!(changed(&changes));
        dir.write("d/b", "");
        assert!(changed(&changes));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_elsewhere() {
        each(|io| {
            use std::os::unix::fs::symlink;
            let dir = Dir::new("link");
            dir.write("one", "1");
            dir.write("two", "2");
            symlink(dir.0.join("one"), dir.0.join("link")).unwrap();
            let (_watch, changes) = watch(&io, &dir.0.join("link"), Interest::Entries);
            dir.write("one", "changed");
            assert!(changed(&changes));
            symlink(dir.0.join("two"), dir.0.join("new")).unwrap();
            std::fs::rename(dir.0.join("new"), dir.0.join("link")).unwrap();
            assert!(changed(&changes));
            dir.write("two", "changed");
            assert!(changed(&changes));
            dir.write("one", "unseen");
            assert!(quiet(&changes));
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_path_above_which_is_no_directory() {
        each(|io| {
            let dir = Dir::new("blocked");
            dir.write("file", "");
            std::os::unix::fs::symlink(dir.0.join("nowhere"), dir.0.join("dangling")).unwrap();
            for blocked in ["file", "dangling"] {
                let path = dir.0.join(blocked).join("b/c");
                let (sender, watched) = channel();
                let io = io.clone();
                std::thread::spawn(move || sender.send(watch(&io, &path, Interest::Entries)));
                let (_watch, changes) = watched.recv_timeout(Duration::from_secs(5)).expect(blocked);
                assert!(quiet(&changes), "{blocked}");
                std::fs::remove_file(dir.0.join(blocked)).unwrap();
                dir.write(&format!("{blocked}/b/c"), "1");
                assert!(changed(&changes), "{blocked}");
            }
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reading_wakes_nobody() {
        each(|io| {
            let dir = Dir::new("read");
            dir.write("d/a", "1");
            let (_watch, changes) = watch(&io, &dir.0.join("d"), Interest::Contents);
            std::fs::read(dir.0.join("d/a")).unwrap();
            _ = std::fs::read_dir(dir.0.join("d")).unwrap().count();
            assert!(quiet(&changes));
        });
    }
}
