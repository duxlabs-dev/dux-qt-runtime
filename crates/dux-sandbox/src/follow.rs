//! Files of the system that say something else while a worker runs: which name servers there are, and the time zone.
//!
//! They are replaced whenever that changes, and a mount of one would stay the old one. So the worker sees a folder with a
//! copy of it, which is kept as the file is.

use std::fs::{self, DirBuilder};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use rustix::fs::inotify::{CreateFlags, Reader, WatchFlags, add_watch, init};
use rustix::io::Errno;

use crate::reactor::{Interest, Key, Scope, Watched};

/// Links that are followed from one.
const LINKS: usize = 32;

#[derive(Clone)]
pub struct Copy {
    pub from: PathBuf,
    /// One for all workers of the user, whose shells all write the same into it. It has a file of the same name.
    pub dir: PathBuf,
    /// Where it leads says something too: the name of the zone.
    is_link: bool,
}

#[derive(PartialEq)]
enum Content {
    Link(PathBuf),
    Text(Vec<u8>),
}

impl Copy {
    pub fn name_servers() -> Option<Self> {
        Self::of_system("/etc/resolv.conf", "dux-sandbox-resolver", false)
    }

    pub fn time_zone() -> Option<Self> {
        Self::of_system("/etc/localtime", "dux-sandbox-zone", true)
    }

    /// `None` if there is no place for it.
    fn of_system(from: &str, dir: &str, is_link: bool) -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(dir);
        let copy = Self { from: from.into(), dir, is_link };
        copy.update().is_ok().then_some(copy)
    }

    pub fn file(&self) -> PathBuf {
        self.dir.join(self.from.file_name().unwrap_or_default())
    }

    fn read(&self, path: &Path) -> io::Result<Content> {
        match fs::read_link(path) {
            // As seen from where it is.
            Ok(to) if self.is_link => Ok(Content::Link(path.parent().unwrap_or(path).join(to))),
            _ => fs::read(path).map(Content::Text),
        }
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
        let file = self.file();
        let Ok(content) = self.read(&self.from) else {
            if self.is_link {
                // The zone is UTC then. Without name servers the last ones stay: there is no network either.
                let _ = fs::remove_file(file);
            }
            return Ok(());
        };
        if self.read(&file).is_ok_and(|old| old == content) {
            return Ok(());
        }
        let new = self.dir.join(format!("new.{}", std::process::id()));
        let _ = fs::remove_file(&new);
        match content {
            Content::Link(to) => symlink(to, &new)?,
            Content::Text(text) => fs::write(&new, text)?,
        }
        fs::rename(&new, &file)
    }

    /// The folders in which something can replace the file, or a link on the way to it.
    fn folders(&self) -> Vec<PathBuf> {
        let (mut folders, mut path) = (Vec::new(), self.from.clone());
        'links: for _ in 0..LINKS {
            let mut way = PathBuf::new();
            let mut parts = path.components();
            while let Some(part) = parts.next() {
                let folder = way.clone();
                way.push(part);
                if let Ok(to) = fs::read_link(&way) {
                    path = folder.join(to).join(parts.as_path());
                    folders.push(folder);
                    continue 'links;
                }
            }
            folders.extend(path.parent().map(Path::to_owned));
            break;
        }
        folders
    }
}

/// Keeps copies as the files are.
pub struct Follower {
    copies: Vec<Copy>,
    changes: Watched<OwnedFd>,
}

impl Follower {
    pub fn new(scope: &Scope, copies: Vec<Copy>) -> io::Result<Self> {
        let changes = scope.watch(init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?, Interest::READ)?;
        let follower = Self { copies, changes };
        follower.follow();
        Ok(follower)
    }

    pub fn key(&self) -> Key {
        self.changes.key()
    }

    /// First the folders, so that nothing is missed in between. One that is looked at already stays so.
    fn follow(&self) {
        let flags = WatchFlags::CREATE | WatchFlags::MOVED_TO | WatchFlags::CLOSE_WRITE | WatchFlags::ONLYDIR;
        let flags = flags | WatchFlags::DELETE | WatchFlags::DELETE_SELF | WatchFlags::MOVE_SELF;
        for copy in &self.copies {
            for folder in copy.folders() {
                // For one that isn't there, where it will be made.
                let _ = folder.ancestors().find(|folder| add_watch(&*self.changes, *folder, flags).is_ok());
            }
            let _ = copy.update();
        }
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

    const NAME: &str = "resolv.conf";

    /// Until the copies are as `is_right` wants them.
    fn wait(reactor: &mut Reactor, follower: &Follower, is_right: impl Fn() -> bool) {
        let mut limit = reactor.scope(Owner { worker: 1, part: 1 }).timer();
        limit.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(20)));
        while !is_right() {
            assert_eq!(reactor.wait().unwrap().key, follower.key());
            follower.happened().unwrap();
        }
    }

    #[test]
    fn a_worker_hears_of_another_time_zone() {
        let base = std::env::temp_dir().join(format!("dux-zone-{}", std::process::id()));
        let (etc, zones) = (base.join("etc"), base.join("zoneinfo"));
        [&etc, &zones].into_iter().for_each(|dir| fs::create_dir_all(dir).unwrap());
        ["Paris", "Tokyo"].into_iter().for_each(|name| fs::write(zones.join(name), name).unwrap());
        let from = etc.join("localtime");
        symlink("../zoneinfo/Paris", &from).unwrap();
        let mut reactor = Reactor::new().unwrap();
        let copy = Copy { from: from.clone(), dir: base.join("copy"), is_link: true };
        let file = copy.file();
        let follower = Follower::new(&reactor.scope(Owner { worker: 1, part: 0 }), vec![copy]).unwrap();
        let leads_to = |name: &str| file.canonicalize().is_ok_and(|real| real.ends_with(name));
        assert!(leads_to("zoneinfo/Paris"));
        fs::remove_file(&from).unwrap();
        symlink("../zoneinfo/Tokyo", &from).unwrap();
        wait(&mut reactor, &follower, || leads_to("zoneinfo/Tokyo"));
        fs::remove_file(&from).unwrap();
        wait(&mut reactor, &follower, || fs::symlink_metadata(&file).is_err());
        fs::write(&from, "rules").unwrap();
        wait(&mut reactor, &follower, || fs::read(&file).is_ok_and(|text| text == b"rules"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_worker_hears_of_a_folder_on_the_way_that_leads_elsewhere() {
        let base = std::env::temp_dir().join(format!("dux-way-{}", std::process::id()));
        let (etc, run) = (base.join("etc"), base.join("run"));
        fs::create_dir_all(&etc).unwrap();
        for version in ["1", "2"] {
            fs::create_dir_all(run.join(version)).unwrap();
            fs::write(run.join(version).join(NAME), version).unwrap();
        }
        let (from, current) = (etc.join(NAME), run.join("current"));
        symlink("1", &current).unwrap();
        symlink(Path::new("../run/current").join(NAME), &from).unwrap();
        let mut reactor = Reactor::new().unwrap();
        let copy = Copy { from, dir: base.join("copy"), is_link: false };
        let file = copy.file();
        let follower = Follower::new(&reactor.scope(Owner { worker: 1, part: 0 }), vec![copy]).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"1");
        fs::remove_file(&current).unwrap();
        symlink("2", &current).unwrap();
        wait(&mut reactor, &follower, || fs::read(&file).is_ok_and(|text| text == b"2"));
        fs::remove_dir_all(base).unwrap();
    }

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
        let copy = Copy { from: from.clone(), dir: base.join("copy"), is_link: false };
        let follower = Follower::new(&scope, vec![copy.clone()]).unwrap();
        let mut is_told = |text: &str| {
            wait(&mut reactor, &follower, || fs::read_to_string(copy.file()).is_ok_and(|now| now == text));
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
