//! Puts a new file in the place of an old one.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// How many files may wait to be closed. A disk that is that far behind is waited for.
const MOST: usize = 8;

/// The file that a save replaces. On ext4 a rename over a file that is still being written out waits for the disk.
/// While this holds the file, closing it waits instead.
#[must_use = "dropping it can wait for the disk"]
#[derive(Debug, Default)]
pub struct Replaced(Option<File>);

impl Replaced {
    pub fn of(path: &Path) -> Self {
        Self(hold(path).ok())
    }

    /// Has another thread wait for the disk.
    pub fn close_later(self) {
        let Some(file) = self.0 else { return };
        CLOSING.add(file, || std::thread::Builder::new().name("closing".into()).spawn(|| CLOSING.work()).map(drop));
    }
}

/// Neither needs the right to read the file nor waits for the other end of a pipe.
#[cfg(target_os = "linux")]
fn hold(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    File::options().read(true).custom_flags(rustix::fs::OFlags::PATH.bits() as i32).open(path)
}

/// Windows refuses to replace a file that is open.
#[cfg(not(target_os = "linux"))]
fn hold(_: &Path) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn rename(new: &Path, place: &Path) -> io::Result<Replaced> {
    let replaced = Replaced::of(place);
    fs::rename(new, place).map(|()| replaced)
}

pub fn write(place: &Path, bytes: &[u8]) -> io::Result<Replaced> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut temporary = place.as_os_str().to_owned();
    temporary.push(format!(".{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let temporary = Path::new(&temporary);
    let mut file = File::create_new(temporary)?;
    let written = file.write_all(bytes);
    drop(file);
    let written = written.and_then(|()| rename(temporary, place));
    if written.is_err() {
        _ = fs::remove_file(temporary);
    }
    written
}

/// Waits until every replaced file is closed.
pub fn finish() {
    CLOSING.finish();
}

static CLOSING: Closing = Closing::new();

struct Closing {
    waiting: Mutex<Waiting>,
    done: Condvar,
}

struct Waiting {
    files: VecDeque<File>,
    /// Somebody closes them, until none is left.
    busy: bool,
}

impl Closing {
    const fn new() -> Self {
        Self { waiting: Mutex::new(Waiting { files: VecDeque::new(), busy: false }), done: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, file: File, start: impl FnOnce() -> io::Result<()>) {
        let mut waiting = self.lock();
        if waiting.files.len() == MOST {
            drop(waiting);
            drop(file);
            return;
        }
        waiting.files.push_back(file);
        if std::mem::replace(&mut waiting.busy, true) {
            return;
        }
        drop(waiting);
        if start().is_err() {
            self.work();
        }
    }

    fn work(&self) {
        while let Some(file) = self.next() {
            drop(file);
        }
    }

    fn next(&self) -> Option<File> {
        let mut waiting = self.lock();
        let file = waiting.files.pop_front();
        if file.is_none() {
            waiting.busy = false;
            self.done.notify_all();
        }
        file
    }

    fn finish(&self) {
        drop(self.done.wait_while(self.lock(), |waiting| waiting.busy));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("dux-replace-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder.canonicalize().unwrap())
        }

        fn save(&self, text: &str) -> Replaced {
            let place = self.0.join("saved");
            let replaced = write(&place, text.as_bytes()).unwrap();
            assert_eq!(fs::read_to_string(place).unwrap(), text);
            replaced
        }

        fn held(&self) -> usize {
            let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
            open.filter_map(|f| fs::read_link(f.path()).ok()).filter(|to| to.starts_with(&self.0)).count()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_replaced_file_outlives_the_rename_but_not_a_new_program() {
        let folder = Folder::new("held");
        assert!(folder.save("first").0.is_none());
        let replaced = folder.save("second");
        assert_eq!(folder.held(), 1);
        let file = replaced.0.as_ref().unwrap();
        assert_eq!(file.metadata().unwrap().len(), 5);
        assert!(rustix::io::fcntl_getfd(file).unwrap().contains(rustix::io::FdFlags::CLOEXEC));
        let seen = std::process::Command::new("ls").arg("-l").arg("/proc/self/fd").output().unwrap();
        let seen = String::from_utf8(seen.stdout).unwrap();
        assert!(!seen.contains("dux-replace-held"), "{seen}");
        drop(replaced);
        assert_eq!(folder.held(), 0);
    }

    #[test]
    fn a_file_that_may_not_be_read_is_held() {
        use std::os::unix::fs::PermissionsExt;
        let folder = Folder::new("mode");
        _ = folder.save("first");
        fs::set_permissions(folder.0.join("saved"), fs::Permissions::from_mode(0o200)).unwrap();
        assert!(folder.save("second").0.is_some());
    }

    #[test]
    fn only_so_many_files_wait_and_leaving_waits_for_them() {
        let folder = Folder::new("most");
        let closing = Arc::new(Closing::new());
        _ = folder.save("first");
        let mut started = 0;
        for i in 0..MOST * 3 {
            let file = folder.save(&i.to_string()).0.unwrap();
            closing.add(file, || {
                started += 1;
                Ok(())
            });
        }
        assert_eq!((folder.held(), started), (MOST, 1));

        let (left, leaving) = channel();
        let own = closing.clone();
        let waits = std::thread::spawn(move || {
            own.finish();
            left.send(()).unwrap();
        });
        assert!(leaving.recv_timeout(Duration::from_millis(100)).is_err());
        closing.work();
        leaving.recv_timeout(Duration::from_secs(10)).unwrap();
        waits.join().unwrap();
        assert_eq!(folder.held(), 0);
    }

    #[test]
    fn without_a_thread_the_caller_closes_it() {
        let folder = Folder::new("none");
        let closing = Closing::new();
        _ = folder.save("first");
        for i in 0..3 {
            closing.add(folder.save(&i.to_string()).0.unwrap(), || Err(io::Error::other("no thread")));
            assert_eq!(folder.held(), 0);
            closing.finish();
        }
    }
}
