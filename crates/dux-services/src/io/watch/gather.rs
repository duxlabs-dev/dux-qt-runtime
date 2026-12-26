//! Gathers the paths that are watched or let go within a turn for a system that starts again with each change, as the
//! one of macOS does, and tells it of all at once on a thread of its own.
//!
//! Until then it watches nothing new, so whatever changed in the meantime is looked for afterwards.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::service::lock;

/// A turn that watches several paths goes from one to the next faster than this.
const QUIET: Duration = Duration::from_millis(5);
/// A path is not left alone for longer, however many follow.
const LONGEST: Duration = Duration::from_millis(50);
/// After the system refused a path.
const AGAIN: Duration = Duration::from_secs(2);
/// How far the time of a file may be behind the clock.
const COARSE: Duration = Duration::from_millis(if cfg!(target_vendor = "apple") { 0 } else { 20 });

/// A path, and whether to watch it.
pub type Change = (PathBuf, bool);

pub trait System: Send + 'static {
    /// Does all of them with one start. The result is what it couldn't watch.
    fn change(&mut self, changes: Vec<Change>) -> Vec<PathBuf>;
}

pub struct Gather<S> {
    system: Mutex<Watching<S>>,
    waiting: Mutex<Waiting>,
    /// Gets the paths that may have changed before they were watched.
    late: Box<dyn Fn(Vec<PathBuf>) + Send + Sync>,
}

struct Watching<S> {
    system: S,
    paths: BTreeSet<PathBuf>,
}

#[derive(Default)]
struct Waiting {
    paths: BTreeMap<PathBuf, Wanted>,
    /// Of the first path and the last one. Without them, no thread is there to take the paths.
    times: Option<(Instant, Instant)>,
}

#[derive(Clone, Copy)]
struct Wanted {
    watch: bool,
    /// What a directory holds matters, not only its names.
    contents: bool,
    since: SystemTime,
}

impl<S: System> Gather<S> {
    pub fn new(system: S, late: impl Fn(Vec<PathBuf>) + Send + Sync + 'static) -> Arc<Self> {
        let system = Mutex::new(Watching { system, paths: BTreeSet::new() });
        Arc::new(Self { system, waiting: Mutex::default(), late: Box::new(late) })
    }

    pub fn watch(self: &Arc<Self>, path: PathBuf, contents: bool) {
        self.want(path, Wanted { watch: true, contents, since: SystemTime::now() - COARSE });
    }

    pub fn unwatch(self: &Arc<Self>, path: PathBuf) {
        self.want(path, Wanted { watch: false, contents: false, since: SystemTime::now() });
    }

    fn want(self: &Arc<Self>, path: PathBuf, wanted: Wanted) {
        let mut waiting = lock(&self.waiting);
        waiting.add(path, wanted);
        let now = Instant::now();
        let first = waiting.times.map(|(first, _)| first);
        waiting.times = Some((first.unwrap_or(now), now));
        drop(waiting);
        if first.is_none() {
            let gather = Arc::downgrade(self);
            let run = move || {
                // Not kept while it sleeps: whoever watched may be gone by then.
                while let Some(pause) = gather.upgrade().and_then(|gather| gather.step()) {
                    thread::sleep(pause);
                }
            };
            if thread::Builder::new().name("watch".into()).spawn(run).is_err() {
                self.start();
                lock(&self.waiting).times = None;
            }
        }
    }

    /// Starts once the turn is over. The result is how long to wait until the next step, or nothing at the end.
    fn step(&self) -> Option<Duration> {
        let (first, last) = lock(&self.waiting).times?;
        let left = (last + QUIET).min(first + LONGEST).saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return Some(left);
        }
        let refused = self.start();
        let mut waiting = lock(&self.waiting);
        if waiting.paths.is_empty() {
            waiting.times = None;
            return None;
        }
        let now = Instant::now();
        waiting.times = Some((now, now));
        Some(if refused { AGAIN } else { QUIET })
    }

    /// Whether the system refused something, which waits for the next start.
    fn start(&self) -> bool {
        let mut watching = lock(&self.system);
        // Taken with the system, so that a later change of a path never comes before an earlier one.
        let wanted = std::mem::take(&mut lock(&self.waiting).paths);
        let changes = wanted.iter().filter(|(path, wanted)| wanted.watch || watching.paths.contains(*path));
        let changes: Vec<_> = changes.map(|(path, wanted)| (path.clone(), wanted.watch)).collect();
        if changes.is_empty() {
            return false;
        }
        let refused = watching.system.change(changes);
        for (path, wanted) in &wanted {
            if wanted.watch && !refused.contains(path) {
                watching.paths.insert(path.clone());
            } else {
                watching.paths.remove(path);
            }
        }
        drop(watching);

        let mut again = false;
        let mut late = Vec::new();
        for (path, wanted) in wanted.into_iter().filter(|(_, wanted)| wanted.watch) {
            if refused.contains(&path) && path.exists() {
                again = true;
                let mut waiting = lock(&self.waiting);
                // Unless it was let go meanwhile.
                if waiting.paths.get(&path).is_none_or(|newer| newer.watch) {
                    waiting.add(path, wanted);
                }
            } else if has_changed(&path, wanted).unwrap_or(true) {
                late.push(path);
            }
        }
        if !late.is_empty() {
            (self.late)(late);
        }
        again
    }
}

impl Waiting {
    fn add(&mut self, path: PathBuf, mut wanted: Wanted) {
        if let Some(earlier) = self.paths.get(&path).filter(|earlier| earlier.watch && wanted.watch) {
            wanted.contents |= earlier.contents;
            wanted.since = wanted.since.min(earlier.since);
        }
        self.paths.insert(path, wanted);
    }
}

/// An error means that something went away.
fn has_changed(path: &Path, wanted: Wanted) -> io::Result<bool> {
    let meta = path.metadata()?;
    if is_newer(&meta, wanted.since) {
        return Ok(true);
    }
    if wanted.contents && meta.is_dir() {
        for entry in path.read_dir()? {
            if is_newer(&entry?.metadata()?, wanted.since) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn is_newer(meta: &Metadata, since: SystemTime) -> bool {
    // Also set by what leaves the time of the contents alone, like a rename, and by nobody at will.
    #[cfg(unix)]
    let changed = {
        use std::os::unix::fs::MetadataExt;
        let nanos = u32::try_from(meta.ctime_nsec()).unwrap_or_default();
        u64::try_from(meta.ctime()).ok().map(|secs| SystemTime::UNIX_EPOCH + Duration::new(secs, nanos))
    };
    #[cfg(not(unix))]
    let changed = meta.modified().ok().max(meta.created().ok());
    changed.is_some_and(|changed| changed >= since)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::super::tests::Dir;
    use super::*;

    /// Tells of each start and its thread, and refuses as many as told.
    struct Fake {
        starts: Sender<(Vec<Change>, thread::ThreadId)>,
        refuses: usize,
        /// Done while it starts.
        meanwhile: Box<dyn FnMut() + Send>,
    }

    impl System for Fake {
        fn change(&mut self, changes: Vec<Change>) -> Vec<PathBuf> {
            (self.meanwhile)();
            let refused = std::mem::take(&mut self.refuses);
            let paths = changes.iter().take(refused).map(|(path, _)| path.clone()).collect();
            _ = self.starts.send((changes, thread::current().id()));
            paths
        }
    }

    struct Test {
        dir: Dir,
        gather: Arc<Gather<Fake>>,
        starts: Receiver<(Vec<Change>, thread::ThreadId)>,
        late: Receiver<Vec<PathBuf>>,
    }

    impl Test {
        fn new(name: &str, refuses: usize, meanwhile: impl Fn(&Path) + Send + 'static) -> Self {
            let dir = Dir::new(name);
            for name in ["a/file", "b/file", "c/file"] {
                dir.write(name, "1");
            }
            // Past what counts as just changed.
            thread::sleep(COARSE * 3);
            let root = dir.0.clone();
            let ((starts, started), (sender, late)) = (channel(), channel());
            let fake = Fake { starts, refuses, meanwhile: Box::new(move || meanwhile(&root)) };
            let gather = Gather::new(fake, move |paths| _ = sender.send(paths));
            Self { dir, gather, starts: started, late }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.0.join(name)
        }

        fn started(&self) -> Vec<Change> {
            let (changes, thread) = self.starts.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_ne!(thread, thread::current().id());
            changes
        }

        fn is_quiet(&self) -> bool {
            self.starts.recv_timeout(Duration::from_millis(100)).is_err() && self.late.try_recv().is_err()
        }
    }

    #[test]
    fn the_paths_of_a_turn_start_it_once() {
        let test = Test::new("turn", 0, |_| {});
        // Of one that comes and goes within the turn, the system hears nothing.
        test.gather.watch(test.path("c"), true);
        for name in ["a", "b", "a"] {
            test.gather.watch(test.path(name), true);
        }
        test.gather.unwatch(test.path("c"));
        assert_eq!(test.started(), [(test.path("a"), true), (test.path("b"), true)]);
        assert!(test.is_quiet());

        test.gather.unwatch(test.path("a"));
        test.gather.watch(test.path("c"), true);
        assert_eq!(test.started(), [(test.path("a"), false), (test.path("c"), true)]);
        assert!(test.is_quiet());
        test.gather.unwatch(test.path("a"));
        assert!(test.is_quiet());
    }

    #[test]
    fn a_change_before_the_start_is_not_missed() {
        // In a file of a directory, which leaves the directory's own times alone.
        let test = Test::new("late", 0, |root| std::fs::write(root.join("a/file"), "2").unwrap());
        for name in ["a", "b"] {
            test.gather.watch(test.path(name), true);
        }
        // Only its names matter.
        test.gather.watch(test.path("c"), false);
        assert_eq!(test.started().len(), 3);
        assert_eq!(test.late.recv_timeout(Duration::from_secs(10)).unwrap(), [test.path("a")]);

        let test = Test::new("gone", 0, |root| std::fs::remove_dir_all(root.join("b")).unwrap());
        test.gather.watch(test.path("b"), false);
        assert_eq!(test.late.recv_timeout(Duration::from_secs(10)).unwrap(), [test.path("b")]);
    }

    #[test]
    fn what_the_system_refuses_is_tried_again() {
        let test = Test::new("refused", 1, |_| {});
        test.gather.watch(test.path("a"), true);
        test.gather.watch(test.path("b"), true);
        assert_eq!(test.started().len(), 2);
        std::fs::write(test.path("a/file"), "2").unwrap();
        assert_eq!(test.started(), [(test.path("a"), true)]);
        assert_eq!(test.late.recv_timeout(Duration::from_secs(10)).unwrap(), [test.path("a")]);
        assert!(test.is_quiet());
    }

    #[test]
    fn a_thread_without_an_owner_ends() {
        let test = Test::new("owner", 0, |_| {});
        test.gather.watch(test.path("a"), true);
        drop(test.gather);
        assert!(test.late.recv_timeout(Duration::from_secs(10)).is_err());
    }
}
