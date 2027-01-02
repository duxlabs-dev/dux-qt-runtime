//! Files as a worker sees them, for the programs that the shell runs for it.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, PROC_SUPER_MAGIC, ResolveFlags};
use rustix::io::Errno;
use rustix::process::{Resource, getrlimit};

use crate::host::{FileArgument, FileMode};

/// Files of a worker that one program is given.
const MAX_FILES: usize = 16;
const SYSFS_MAGIC: i64 = 0x6265_6572;

/// Whether the shell is far from the number of files it may have open. Asked before it opens some for a worker.
pub fn files_left() -> bool {
    // It gets the lowest number that is free, so all below it are taken.
    let Ok(next) = rustix::fs::open("/dev/null", OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) else { return false };
    let Some(most) = getrlimit(Resource::Nofile).current else { return true };
    u64::try_from(next.as_raw_fd()).is_ok_and(|next| next < most - most / 4)
}

/// In the words of the system, without the number that the standard library adds.
pub(crate) fn reason(error: impl Into<io::Error>) -> String {
    let text = error.into().to_string();
    text.split(" (os error").next().unwrap_or_default().to_owned()
}

/// The file system as a running worker sees it, for the shell to open files in.
#[derive(Default)]
pub struct WorkerRoot(Option<OwnedFd>);

impl WorkerRoot {
    /// Takes the root of the sandbox that this process, a child of ours, is the outer Bubblewrap of. Only once the worker
    /// runs: before that it can still be the host's.
    pub fn take(&mut self, bubblewrap: u32) {
        self.0 = sandbox_root(bubblewrap).ok().flatten();
    }

    /// What a path leads to for the worker. Links lead to what they do in the sandbox, and never out of it.
    fn open(&self, path: &str, mode: FileMode) -> Result<OwnedFd, String> {
        let root = self.0.as_ref().ok_or_else(|| format!("{path}: the worker's files cannot be reached"))?;
        open_in(root, path, mode).map_err(|reason| format!("{path}: {reason}"))
    }
}

fn sandbox_root(bubblewrap: u32) -> io::Result<Option<OwnedFd>> {
    let children = std::fs::read_to_string(format!("/proc/{bubblewrap}/task/{bubblewrap}/children"))?;
    let Some(child) = children.split(' ').next().filter(|child| child.parse::<u32>().is_ok()) else { return Ok(None) };
    let folder = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    // This folder stays that process's, whoever gets its number later.
    let process = rustix::fs::open(format!("/proc/{child}"), folder, Mode::empty())?;
    let root = rustix::fs::openat(&process, "root", folder, Mode::empty())?;
    let status = rustix::fs::openat(&process, "status", OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())?;
    let status = io::read_to_string(std::fs::File::from(status))?;
    let ours =
        status.lines().any(|line| line.strip_prefix("PPid:").is_some_and(|by| by.trim() == bubblewrap.to_string()));
    let (inside, host) = (rustix::fs::fstat(&root)?, rustix::fs::stat("/")?);
    let apart = (inside.st_dev, inside.st_ino) != (host.st_dev, host.st_ino);
    Ok((ours && apart).then_some(root))
}

fn open_in(root: &OwnedFd, path: &str, mode: FileMode) -> Result<OwnedFd, String> {
    let open = |flags, rights| {
        let resolve = ResolveFlags::NO_MAGICLINKS | ResolveFlags::IN_ROOT;
        rustix::fs::openat2(root, path, flags | OFlags::CLOEXEC, rights, resolve)
    };
    let folder = if mode == FileMode::Path { OFlags::DIRECTORY } else { OFlags::empty() };
    // Without opening it: a pipe or a device can do something when it is.
    let found = match open(OFlags::PATH | folder, Mode::empty()) {
        Ok(found) => found,
        Err(Errno::NOENT) if mode == FileMode::Write => {
            let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NONBLOCK;
            return open(flags, Mode::RUSR | Mode::WUSR).map_err(reason);
        }
        Err(error) => return Err(reason(error)),
    };
    let kind = rustix::fs::fstat(&found).map(|file| FileType::from_raw_mode(file.st_mode)).map_err(reason)?;
    let system = rustix::fs::fstatfs(&found).map_err(reason)?.f_type;
    // The kernel's own files, which the worker is kept from by more than what it can see.
    let kernels = [PROC_SUPER_MAGIC, SYSFS_MAGIC].contains(&system);
    if kernels || (mode != FileMode::Path && kind != FileType::RegularFile) {
        return Err("not a regular file".into());
    }
    let flags = match mode {
        FileMode::Path => return Ok(found),
        FileMode::Read => OFlags::RDONLY,
        FileMode::Write => OFlags::WRONLY,
    };
    // The same file again, with rights to what is in it.
    rustix::fs::open(here(&found), flags | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).map_err(reason)
}

fn here(file: &OwnedFd) -> String {
    format!("/proc/self/fd/{}", file.as_raw_fd())
}

/// The files of a worker that one program of the shell's is given.
pub struct WorkerFiles {
    /// What the program has to inherit, by the same numbers.
    pub open: Vec<OwnedFd>,
    /// To stay for as long as the program runs.
    pub place: Option<Place>,
}

impl WorkerFiles {
    /// Opens each of `files` and puts a path the program can open into the command.
    pub fn open(root: &WorkerRoot, files: &[FileArgument], command: &mut [String]) -> Result<Self, String> {
        if files.len() > MAX_FILES {
            return Err("too many files for one program".into());
        }
        let mut opened = Self { open: Vec::new(), place: None };
        for (number, file) in files.iter().enumerate() {
            let again = files[..number].iter().any(|before| before.argument == file.argument);
            let argument = command.get_mut(file.argument).filter(|_| file.argument > 0 && !again);
            let Some((before, path)) = argument.as_ref().and_then(|text| text.split_at_checked(file.from)) else {
                return Err("not a file of the command".into());
            };
            let (folder, name) = path.rsplit_once('/').unwrap_or_default();
            if !path.starts_with('/') || path.contains('\0') || matches!(name, "" | "." | "..") {
                return Err(format!("not an absolute path to a file: {path}"));
            }
            let is_place = file.mode == FileMode::Path;
            let found = root.open(if is_place { &path[..folder.len() + 1] } else { path }, file.mode)?;
            // The first three are replaced in the program.
            let found = if found.as_raw_fd() > 2 { Ok(found) } else { rustix::io::fcntl_dupfd_cloexec(&found, 3) };
            let found = found.map_err(reason)?;
            let replacement = if is_place {
                // The program would follow it to the host's file of that name.
                let there = rustix::fs::statat(&found, name, AtFlags::SYMLINK_NOFOLLOW);
                if there.is_ok_and(|file| FileType::from_raw_mode(file.st_mode) == FileType::Symlink) {
                    return Err(format!("{path}: is a link"));
                }
                format!("{}/{name}", here(&found))
            } else {
                let place = match opened.place.take() {
                    Some(place) => Ok(place),
                    None => Place::new(),
                };
                let place = opened.place.insert(place.map_err(|_| "no place for the program's files")?);
                // By its own name, as programs go by the end of it.
                let link = place.link(number, name, &here(&found));
                let link = link.ok().and_then(|link| link.into_os_string().into_string().ok());
                link.ok_or("no place for the program's files")?
            };
            let all = format!("{before}{replacement}");
            opened.open.push(found);
            if let Some(argument) = argument {
                *argument = all;
            }
        }
        Ok(opened)
    }
}

/// A folder of the shell's with links to open files. Removed when this is dropped.
pub struct Place {
    path: PathBuf,
    stays: bool,
}

impl Place {
    fn new() -> io::Result<Self> {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_absolute());
        let parent = runtime.unwrap_or_else(std::env::temp_dir);
        loop {
            let number = LAST.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("dux-files-{}-{number}", std::process::id()));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                // Left by another that had this number.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && number < 1 << 20 => {}
                made => return made.map(|()| Self { path, stays: false }),
            }
        }
    }

    fn link(&self, number: usize, name: &str, target: &str) -> io::Result<PathBuf> {
        let folder = self.path.join(number.to_string());
        std::fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let link = folder.join(name);
        rustix::fs::symlinkat(target, CWD, &link)?;
        Ok(link)
    }

    /// For a program that outlives what would remove it.
    pub fn stay(&mut self) {
        self.stays = true;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !self.stays {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::symlink;

    use super::*;

    /// A worker that sees what is in the folder `sandbox` of this, and the program with its command.
    struct Setting {
        folder: PathBuf,
        root: WorkerRoot,
    }

    impl Setting {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("dux-sandbox-{name}-{}", std::process::id()));
            std::fs::create_dir_all(folder.join("sandbox/tmp")).unwrap();
            std::fs::write(folder.join("secret"), "host secret").unwrap();
            std::fs::write(folder.join("sandbox/tmp/own"), "the plugin's").unwrap();
            let open = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
            let root = rustix::fs::open(folder.join("sandbox"), open, Mode::empty()).unwrap();
            Self { folder, root: WorkerRoot(Some(root)) }
        }

        fn tmp(&self, name: &str) -> PathBuf {
            self.folder.join("sandbox/tmp").join(name)
        }

        fn open(&self, argument: &str, from: usize, mode: FileMode) -> Result<(WorkerFiles, String), String> {
            let mut command = ["program".to_owned(), argument.to_owned()];
            let files = [FileArgument { argument: 1, from, mode }];
            WorkerFiles::open(&self.root, &files, &mut command).map(|files| (files, command[1].clone()))
        }
    }

    impl Drop for Setting {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn a_program_gets_the_file_the_plugin_means() {
        let setting = Setting::new("means");
        let (files, argument) = setting.open("if=/tmp/own", 3, FileMode::Read).unwrap();
        let path = argument.strip_prefix("if=").unwrap();
        assert!(path.ends_with("/own"), "{path}");
        assert_eq!(std::fs::read_to_string(path).unwrap(), "the plugin's");
        drop(files);
        assert!(PathBuf::from(path).symlink_metadata().is_err(), "the link is left");

        let (_files, path) = setting.open("/tmp/new", 0, FileMode::Write).unwrap();
        std::fs::OpenOptions::new().write(true).open(path).unwrap().write_all(b"made").unwrap();
        assert_eq!(std::fs::read_to_string(setting.tmp("new")).unwrap(), "made");
        let (_files, path) = setting.open("/tmp/later", 0, FileMode::Path).unwrap();
        assert!(!setting.tmp("later").exists());
        std::fs::write(path, "made later").unwrap();
        assert_eq!(std::fs::read_to_string(setting.tmp("later")).unwrap(), "made later");
    }

    #[test]
    fn links_of_a_plugin_lead_to_nothing_it_cannot_reach_itself() {
        let setting = Setting::new("links");
        let secret = setting.folder.join("secret");
        symlink(&secret, setting.tmp("link")).unwrap();
        symlink(setting.folder.join("missing"), setting.tmp("new")).unwrap();
        symlink("/proc/self/root", setting.tmp("root")).unwrap();
        std::fs::create_dir(setting.folder.join("sandbox/proc")).unwrap();
        let secret = secret.to_str().unwrap();
        for path in ["/tmp/link".to_owned(), format!("/tmp/root{secret}"), format!("/tmp/../../..{secret}")] {
            for mode in [FileMode::Read, FileMode::Write] {
                assert!(setting.open(&path, 0, mode).is_err(), "{path} {mode:?}");
            }
        }
        assert!(setting.open("/tmp/new", 0, FileMode::Write).is_err());
        assert!(!setting.folder.join("missing").exists());
        // The program would follow these itself, to what the host has there.
        for path in ["/tmp/link", "/tmp/new"] {
            assert!(setting.open(path, 0, FileMode::Path).err().unwrap().contains("is a link"));
        }
        assert_eq!(std::fs::read_to_string(secret).unwrap(), "host secret");
    }

    #[test]
    fn only_plain_files_of_the_command_are_opened() {
        let setting = Setting::new("plain");
        // Opening this one would wait for somebody to write to it.
        rustix::fs::mknodat(CWD, setting.tmp("pipe"), FileType::Fifo, Mode::RWXU, 0).unwrap();
        for path in ["/tmp/pipe", "/tmp", "/tmp/", "/tmp/..", "/tmp/.", "tmp/own", "/tmp/own\0", "/", ""] {
            for mode in [FileMode::Read, FileMode::Write] {
                assert!(setting.open(path, 0, mode).is_err(), "{path:?} {mode:?}");
            }
        }
        for from in [1, 8, 9, usize::MAX] {
            assert!(setting.open("/tmp/own", from, FileMode::Read).is_err(), "{from}");
        }
        assert!(setting.open("\u{e4}/tmp/own", 1, FileMode::Read).is_err());
        let twice = [0, 0].map(|from| FileArgument { argument: 1, from, mode: FileMode::Read });
        for files in [
            &twice[..],
            &[FileArgument { argument: 0, ..twice[0].clone() }],
            &[FileArgument { argument: 2, ..twice[0].clone() }],
        ] {
            let mut command = ["/tmp/own".to_owned(), "/tmp/own".to_owned()];
            assert!(WorkerFiles::open(&setting.root, files, &mut command).is_err(), "{files:?}");
        }
    }

    #[test]
    fn what_the_kernel_shows_of_a_process_is_not_opened() {
        let root = rustix::fs::open("/", OFlags::PATH | OFlags::CLOEXEC, Mode::empty()).unwrap();
        for (path, mode) in [
            ("/proc/self/environ", FileMode::Read),
            ("/proc/self/x", FileMode::Path),
            ("/sys/kernel/x", FileMode::Path),
        ] {
            let refused = WorkerRoot(Some(root.try_clone().unwrap())).open(path.trim_end_matches('x'), mode);
            assert!(refused.unwrap_err().contains("not a regular file"), "{path}");
        }
    }
}
