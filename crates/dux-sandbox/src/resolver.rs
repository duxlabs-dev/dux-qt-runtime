//! Which name servers a worker on the host's network asks.
//!
//! The file that says so is replaced whenever the network changes, and a mount of it would stay the old one. So the worker
//! sees a folder with a copy of it, which is kept as the file is.

use std::fs::{self, DirBuilder};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rustix::fs::inotify::{CreateFlags, Reader, WatchFlags, add_watch, init};
use rustix::io::Errno;

use crate::reactor::{Interest, Key, Scope, Watched};

/// The file, in `/etc` and in the folder.
pub const NAME: &str = "resolv.conf";
/// Links that are followed from it.
const LINKS: usize = 8;

#[derive(Clone)]
pub struct Copy {
    from: PathBuf,
    /// One for all workers of the user, whose shells all write the same into it.
    pub dir: PathBuf,
}

impl Copy {
    /// `None` if there is no place for it, or no such file and no folder to wait for it in.
    pub fn of_system() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("dux-sandbox-resolver");
        let copy = Self { from: Path::new("/etc").join(NAME), dir };
        copy.update().is_ok().then_some(copy)
    }

    fn update(&self) -> io::Result<()> {
        // What was read first could otherwise be written last.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        match DirBuilder::new().mode(0o700).create(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        // A link could have been made by a worker that can write beside it.
        if !fs::symlink_metadata(&self.dir)?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        // While there is none the last one stays: there is no network either.
        let Ok(text) = fs::read(&self.from) else { return Ok(()) };
        let file = self.dir.join(NAME);
        if fs::read(&file).is_ok_and(|old| old == text) {
            return Ok(());
        }
        let new = self.dir.join(format!("{NAME}.{}", std::process::id()));
        fs::write(&new, text).and_then(|()| fs::rename(&new, &file))
    }

    /// The folders in which something can replace the file.
    fn folders(&self) -> Vec<PathBuf> {
        let (mut folders, mut path) = (Vec::new(), self.from.clone());
        for _ in 0..LINKS {
            let Some(folder) = path.parent().map(Path::to_owned) else { break };
            let next = fs::read_link(&path).map(|to| folder.join(to));
            folders.push(folder);
            match next {
                Ok(next) => path = next,
                Err(_) => break,
            }
        }
        folders
    }
}

/// Keeps the copy as the file is.
pub struct Follower {
    copy: Copy,
    changes: Watched<OwnedFd>,
}

impl Follower {
    pub fn new(scope: &Scope, copy: Copy) -> io::Result<Self> {
        let changes = scope.watch(init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?, Interest::READ)?;
        let follower = Self { copy, changes };
        follower.follow();
        Ok(follower)
    }

    pub fn key(&self) -> Key {
        self.changes.key()
    }

    /// First the folders, so that nothing is missed in between. One that is looked at already stays so.
    fn follow(&self) {
        let flags = WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::CLOSE_WRITE | WatchFlags::ONLYDIR;
        let flags = flags | WatchFlags::DELETE_SELF | WatchFlags::MOVE_SELF;
        for folder in self.copy.folders() {
            // For one that isn't there, where it will be made.
            let _ = folder.ancestors().find(|folder| add_watch(&*self.changes, *folder, flags).is_ok());
        }
        let _ = self.copy.update();
    }

    /// Something in the folders changed. An error if it can't be told any more.
    pub fn happened(&self) -> io::Result<()> {
        let mut space = [MaybeUninit::uninit(); 4096];
        let mut events = Reader::new(&*self.changes, &mut space);
        loop {
            match events.next() {
                Ok(_) | Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => break,
                Err(error) => return Err(error.into()),
            }
        }
        self.follow();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::reactor::{Owner, Reactor};

    #[test]
    fn a_worker_hears_of_other_name_servers() {
        // The shell can start before what writes the file.
        [false, true].into_iter().for_each(hears);
    }

    fn hears(is_there: bool) {
        let base = std::env::temp_dir().join(format!("dux-resolver-{}-{is_there}", std::process::id()));
        let (etc, run) = (base.join("etc"), base.join("run"));
        fs::create_dir_all(&etc).unwrap();
        if is_there {
            fs::create_dir(&run).unwrap();
        }
        let from = etc.join(NAME);
        symlink(Path::new("../run").join(NAME), &from).unwrap();
        let mut reactor = Reactor::new().unwrap();
        let scope = reactor.scope(Owner { worker: 1, part: 0 });
        let copy = Copy { from: from.clone(), dir: base.join("copy") };
        let follower = Follower::new(&scope, copy.clone()).unwrap();
        let mut limit = scope.timer();
        limit.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(20)));
        let mut is_told = |text: &str| {
            while fs::read_to_string(copy.dir.join(NAME)).ok().as_deref() != Some(text) {
                assert_eq!(reactor.wait().unwrap().key, follower.key());
                follower.happened().unwrap();
            }
        };
        let replace = |file: &Path, text: &str| {
            let new = file.with_extension("new");
            fs::write(&new, text).unwrap();
            fs::rename(new, file).unwrap();
        };
        fs::create_dir_all(&run).unwrap();
        replace(&run.join(NAME), "nameserver 192.0.2.1\n");
        is_told("nameserver 192.0.2.1\n");
        replace(&run.join(NAME), "nameserver 192.0.2.2\n");
        is_told("nameserver 192.0.2.2\n");
        // The service that writes it starts again.
        fs::rename(&run, base.join("old")).unwrap();
        fs::create_dir(&run).unwrap();
        replace(&run.join(NAME), "nameserver 192.0.2.4\n");
        is_told("nameserver 192.0.2.4\n");
        // No link any more.
        replace(&from, "nameserver 192.0.2.3\n");
        is_told("nameserver 192.0.2.3\n");
        fs::remove_dir_all(base).unwrap();
    }
}
