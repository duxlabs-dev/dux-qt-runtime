//! Notices changes of a config's files. They are looked at on another thread: a config can have thousands.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use dux_services::Waker;
use dux_services::io::{self, Interest, Io};
use dux_services::log;
use dux_services::log::{DEFAULT, Logger};

use crate::documents::Files;

pub struct Watch {
    folders: Arc<Mutex<Folders>>,
    /// Something in the folders changed since the files were last compared.
    told: Arc<AtomicBool>,
    looking: Option<Look>,
    failed: Option<Arc<Failed>>,
    /// Nobody looked at the files of `failed` yet.
    fresh: bool,
    wake: Waker,
    logger: Logger,
}

/// The last config that failed to load. It is only tried again once it would read differently.
struct Failed {
    files: Files,
    /// What runs in its place.
    running: Files,
    /// Files of the running one that weren't there.
    gone: OnceLock<Vec<PathBuf>>,
}

impl Failed {
    fn changed(&self, all: &[PathBuf]) -> bool {
        let gone = self.gone.get_or_init(|| self.running.all().into_iter().filter(|f| !f.exists()).collect());
        self.files.all().iter().any(|f| whole(f) && self.files.changed(f))
            || gone.iter().any(|f| whole(f.as_path()))
            || all.iter().any(|f| whole(f) && !self.files.has(f) && self.running.changed(f))
    }
}

/// Editors empty a file before they write it.
fn whole(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| !m.is_file() || m.len() > 0)
}

struct Look {
    files: Files,
    failed: Option<Arc<Failed>>,
    changed: Receiver<bool>,
}

struct Folders {
    io: Io,
    wake: Waker,
    told: Arc<AtomicBool>,
    watched: BTreeMap<PathBuf, io::Watch>,
}

impl Watch {
    pub fn new(io: &Io, wake: Waker, logger: &Logger) -> Self {
        let told = Arc::<AtomicBool>::default();
        let folders = Folders { io: io.clone(), wake: wake.clone(), told: told.clone(), watched: BTreeMap::new() };
        let folders = Arc::new(Mutex::new(folders));
        Self { folders, told, looking: None, failed: None, fresh: false, wake, logger: logger.clone() }
    }

    /// Has the files looked at, which were read before they were watched. [`changed`](Self::changed) tells the result.
    pub fn look(&self) {
        self.told.store(true, Ordering::Release);
        (self.wake)();
    }

    /// Watches the files of a config that failed to load as well, for as long as `running` does in its place.
    pub fn add(&mut self, files: Files, running: Files) {
        self.failed = Some(Arc::new(Failed { files, running, gone: OnceLock::new() }));
        self.fresh = true;
        (self.wake)();
    }

    /// Whether any of the files now differs from what was read. Looks at them if they may have changed.
    pub fn changed(&mut self, files: &Files) -> bool {
        self.failed.take_if(|f| !f.running.same(files));
        if let Some(look) = &self.looking {
            let changed = match look.changed.try_recv() {
                Err(TryRecvError::Empty) => return false,
                result => result.unwrap_or(false),
            };
            let same = look.files.same(files)
                && look.failed.as_ref().map(Arc::as_ptr) == self.failed.as_ref().map(Arc::as_ptr);
            self.looking = None;
            if changed && same {
                return true;
            }
        }
        let told = self.told.swap(false, Ordering::AcqRel);
        if std::mem::take(&mut self.fresh) && self.failed.is_some() || told {
            self.start(files.clone(), told);
        }
        false
    }

    fn start(&mut self, files: Files, compare: bool) {
        let (done, changed) = mpsc::channel();
        let (folders, told, wake, logger) =
            (self.folders.clone(), self.told.clone(), self.wake.clone(), self.logger.clone());
        let (failed, compared) = (self.failed.clone(), files.clone());
        let look = {
            let failed = failed.clone();
            move || {
                let mut folders = folders.lock().unwrap_or_else(PoisonError::into_inner);
                let all = match (compare, failed.is_some()) {
                    (false, _) => Vec::new(),
                    (true, true) => compared.all(),
                    (true, false) => compared.paths(),
                };
                let tried = failed.as_ref().map(|f| f.files.all()).unwrap_or_default();
                // Watched first, so that no change is missed.
                let mut result = Ok(());
                for file in tried.iter().chain(&all) {
                    if let Some(parent) = file.parent() {
                        folders.add(parent, &mut result);
                    }
                    if failed.is_some() && file.is_symlink() {
                        folders.add(file, &mut result);
                    }
                }
                let changed = match &failed {
                    Some(failed) => failed.changed(&all),
                    None => {
                        let mut changed = false;
                        for file in &all {
                            changed |= compared.inspect(file, |link| folders.add(link, &mut result));
                        }
                        changed
                    }
                };
                // Some are only found while others are read.
                if compare && compared.count() > all.len() {
                    told.store(true, Ordering::Release);
                }
                // Only now, for whoever gets it to see that there is more to look at.
                _ = done.send(changed);
                if let Err(e) = result {
                    log!(logger, DEFAULT, Warning, "The config's files are not watched for changes: {e}");
                }
                wake();
            }
        };
        match std::thread::Builder::new().name("config-files".into()).spawn(look) {
            Ok(_) => self.looking = Some(Look { files, failed, changed }),
            Err(e) => log!(self.logger, DEFAULT, Warning, "Could not look for changes of the config: {e}"),
        }
    }
}

impl Folders {
    /// Watches the folders of files, where editors often put a new file in the place of the old one, and what links
    /// lead to. The result is the first thing that can't be watched.
    fn add(&mut self, path: &Path, result: &mut std::io::Result<()>) {
        if self.watched.contains_key(path) {
            return;
        }
        let (told, wake) = (self.told.clone(), self.wake.clone());
        let tell = move || {
            told.store(true, Ordering::Release);
            wake();
        };
        match self.io.watch(path, Interest::Entries, tell) {
            Ok(watch) => _ = self.watched.insert(path.to_owned(), watch),
            Err(e) if result.is_ok() => *result = Err(e),
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::documents::Documents;
    use dux_services::env::Env;

    /// Whether the files changed, once nothing is left to look at.
    fn settled(watch: &mut Watch, files: &Files) -> bool {
        let start = Instant::now();
        loop {
            if watch.changed(files) {
                return true;
            }
            if watch.looking.is_none() {
                return false;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn compares_with_what_was_read() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let file = write("shell.qml", "import QtQml\nQtObject {}\n");
        let open = || {
            let documents = Documents::open(&file, None, Env::default(), None);
            documents.wait();
            documents
        };
        let env = Env::default();
        let mut watch = Watch::new(env.io(), dux_services::service::noop_waker(), &Logger::default());
        let documents = open();
        watch.look();
        assert!(!settled(&mut watch, documents.files()));

        // Before anything watches a file, it may have changed since it was read.
        let documents = open();
        write("shell.qml", "import QtQml\nQtObject { id: other }\n");
        watch.look();
        assert!(settled(&mut watch, documents.files()));
        // Empty while an editor writes it.
        write("shell.qml", "");
        watch.look();
        assert!(!settled(&mut watch, documents.files()));

        // What was found for other documents says nothing of these.
        write("shell.qml", "import QtQml\nQtObject { id: third }\n");
        watch.look();
        assert!(!watch.changed(documents.files()));
        let documents = open();
        assert!(!settled(&mut watch, documents.files()));
    }

    #[test]
    fn a_config_that_failed_is_not_tried_for_ever() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("shell.qml");
        std::fs::write(&file, "import QtQml\nQtObject {}\n").unwrap();
        let env = Env::default();
        let mut watch = Watch::new(env.io(), dux_services::service::noop_waker(), &Logger::default());
        let documents = Documents::open(&file, None, Env::default(), None);
        documents.wait();
        std::fs::write(&file, "broken").unwrap();
        watch.look();
        assert!(settled(&mut watch, documents.files()));
        // Drops what the folder told of the write meanwhile.
        std::thread::sleep(Duration::from_millis(200));
        watch.told.store(false, Ordering::Release);
        let open = |file| {
            let documents = Documents::open(file, None, Env::default(), None);
            documents.wait();
            documents
        };
        watch.add(open(&file).files().clone(), documents.files().clone());
        assert!(!settled(&mut watch, documents.files()));

        // Nor one that failed for a file in a folder that nothing watched yet, unless that was fixed meanwhile.
        let new = |name: &str| {
            let file = dir.path().join(name).join("New.qml");
            std::fs::create_dir(file.parent().unwrap()).unwrap();
            std::fs::write(&file, "broken").unwrap();
            // Drops what the outer folder told of it.
            std::thread::sleep(Duration::from_millis(200));
            watch.told.store(false, Ordering::Release);
            file
        };
        let (same, fixed) = (new("same"), new("fixed"));
        watch.add(open(&same).files().clone(), documents.files().clone());
        assert!(!settled(&mut watch, documents.files()));
        let failed = open(&fixed);
        std::fs::write(&fixed, "import QtQml\nQtObject {}\n").unwrap();
        watch.add(failed.files().clone(), documents.files().clone());
        assert!(settled(&mut watch, documents.files()));
    }

    #[test]
    fn a_failed_config_is_tried_again_when_it_reads_differently() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        let good = "import QtQml\nQtObject {}\n";
        for name in ["shell.qml", "Used.qml", "Other.qml"] {
            write(name, good);
        }
        let open = || {
            let documents = Documents::open(&dir.path().join("shell.qml"), None, Env::default(), None);
            documents.wait();
            documents
        };
        let env = Env::default();
        let mut watch = Watch::new(env.io(), dux_services::service::noop_waker(), &Logger::default());
        let running = open();
        let look = |watch: &mut Watch| {
            watch.look();
            settled(watch, running.files())
        };
        let fail = |watch: &mut Watch| watch.add(open().files().clone(), running.files().clone());
        assert!(!look(&mut watch));
        write("Used.qml", "broken");
        assert!(look(&mut watch));
        fail(&mut watch);
        // Whatever else happens in the folder.
        assert!(!look(&mut watch));
        write("notes.txt", "");
        assert!(!look(&mut watch));
        write("Used.qml", "broken too");
        assert!(look(&mut watch));
        fail(&mut watch);
        assert!(!look(&mut watch));
        write("Used.qml", good);
        assert!(look(&mut watch));

        // It fails without the file, which then is as it was.
        std::fs::remove_file(dir.path().join("Used.qml")).unwrap();
        fail(&mut watch);
        assert!(!look(&mut watch));
        write("Used.qml", good);
        assert!(look(&mut watch));
    }
}
