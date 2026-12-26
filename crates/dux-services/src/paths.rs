//! Where instances live at run time, and how others find them.
//!
//! Ported from src/core/paths.cpp of dux-qt-runtime (LGPL-3.0-only).
//!
//! ```text
//! $XDG_RUNTIME_DIR/quickshell
//!  ├─ by-id/<instance id>/      instance.lock, ipc.sock, log.log, log.qslog
//!  ├─ by-pid/<pid>              → by-id/<instance id>
//!  ├─ by-shell/<shell id>/<id>  → by-id/<instance id>
//!  └─ by-path/<path id>         → by-shell/<shell id>
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use md5::{Digest, Md5};

use crate::env::Env;
use crate::filelock::{self, LockResult};
use crate::instance::{InstanceInfo, InstanceLockInfo};
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::datastream;
use crate::qt::path::{sorted_entries, to_string};
use crate::qt::text::quote;

const PATHS: Category = Category::new("quickshell.paths", Level::Warning);

/// The id of a config file's path, which is also the id of a shell that doesn't name one.
pub fn path_id(config_path: &str) -> String {
    format!("{:x}", Md5::digest(config_path))
}

fn show(path: &Path) -> String {
    quote(&to_string(path))
}

/// The runtime directory all instances of the user share.
#[derive(Clone)]
pub struct RuntimeDir {
    root: PathBuf,
    logger: Logger,
}

/// The instances found in one directory.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instances {
    pub live: Vec<InstanceLockInfo>,
    /// Running, but on another display than the one asked for.
    pub mismatched: Vec<InstanceLockInfo>,
    pub dead: Vec<InstanceLockInfo>,
}

impl RuntimeDir {
    /// `None` if the directory can't be created.
    pub fn open(env: &Env, logger: &Logger) -> Option<Self> {
        let runtime_dir = match env.non_empty("XDG_RUNTIME_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => {
                let dir = default_runtime_dir();
                log!(logger, PATHS, Info, "XDG_RUNTIME_DIR was not set, defaulting to {}", show(&dir));
                dir
            }
        };
        let root = runtime_dir.join("quickshell");
        log!(logger, PATHS, Debug, "Initialized base runtime path: {}", show(&root));
        if let Err(error) = fs::create_dir_all(&root) {
            let root = show(&root);
            log!(logger, PATHS, Critical, "Could not create base runtime directory at {root}: {error}");
            return None;
        }
        Some(Self { root, logger: logger.clone() })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn by_id(&self) -> PathBuf {
        self.root.join("by-id")
    }

    pub fn by_pid(&self) -> PathBuf {
        self.root.join("by-pid")
    }

    pub fn by_path(&self) -> PathBuf {
        self.root.join("by-path")
    }

    /// The directory of one instance.
    pub fn instance(&self, instance_id: &str) -> PathBuf {
        self.by_id().join(instance_id)
    }

    pub fn ipc_path(&self, instance_id: &str) -> PathBuf {
        self.instance(instance_id).join("ipc.sock")
    }

    /// What the lock file in an instance's directory says, if there is one.
    pub fn check_lock(&self, dir: &Path) -> Option<InstanceLockInfo> {
        let mut file = File::open(dir.join("instance.lock")).ok()?;
        let holder = filelock::holder(&file);
        let mut data = Vec::new();
        file.read_to_end(&mut data).ok()?;
        // A lock that is still being written, or was written by something else, names no instance.
        let instance: InstanceInfo = datastream::decode(&data).unwrap_or_default();
        let pid = holder.map(|h| h.pid.unwrap_or(instance.pid));
        Some(InstanceLockInfo { pid, instance })
    }

    /// The instances in a directory of links to them. An empty display matches all.
    pub fn collect(&self, dir: &Path, display: &str) -> Instances {
        log!(self.logger, PATHS, Debug, "Collecting instances from {}", show(dir));
        let mut found = Instances::default();
        for path in sorted_entries(dir).into_iter().filter(|p| p.is_dir()) {
            let Some(info) = self.check_lock(&path) else {
                log!(self.logger, PATHS, Debug, "Skipped potential instance at {}", show(&path));
                continue;
            };
            log!(
                self.logger,
                PATHS,
                Debug,
                "Found instance {} (pid {}) at {}",
                quote(&info.instance.instance_id),
                info.pid.unwrap_or(-1),
                show(&path)
            );
            if info.is_dead() {
                found.dead.push(info);
            } else if !display.is_empty() && info.instance.display != display {
                log!(self.logger, PATHS, Debug, "Skipped instance with mismatched display at {}", show(&path));
                found.mismatched.push(info);
            } else {
                found.live.push(info);
            }
        }
        found
    }
}

pub(crate) fn default_runtime_dir() -> PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    return PathBuf::from(format!("/run/user/{}", rustix::process::getuid()));
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    std::env::temp_dir()
}

/// Directories a config names in its pragmas instead of the default ones. `$BASE` stands for the standard one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirOverrides {
    pub data: String,
    pub state: String,
    pub cache: String,
}

/// The directories of the running instance, created when first asked for.
pub struct ShellPaths {
    runtime: Option<RuntimeDir>,
    env: Env,
    logger: Logger,
    instance: InstanceInfo,
    path_id: String,
    overrides: DirOverrides,
}

/// Holds the lock that marks an instance as running. Drop it only when the process ends.
#[must_use]
pub struct InstanceLock(#[allow(dead_code)] File);

impl ShellPaths {
    pub fn new(env: &Env, instance: InstanceInfo, path_id: String, overrides: DirOverrides, logger: &Logger) -> Self {
        let runtime = RuntimeDir::open(env, logger);
        Self { runtime, env: env.clone(), logger: logger.clone(), instance, path_id, overrides }
    }

    pub fn runtime(&self) -> Option<&RuntimeDir> {
        self.runtime.as_ref()
    }

    pub fn instance(&self) -> &InstanceInfo {
        &self.instance
    }

    fn create(&self, dir: PathBuf, what: &str) -> Option<PathBuf> {
        match fs::create_dir_all(&dir) {
            Ok(()) => Some(dir),
            Err(error) => {
                log!(self.logger, PATHS, Critical, "Could not create {what} directory at {}: {error}", show(&dir));
                None
            }
        }
    }

    /// The directory other instances of the shell are linked in too.
    pub fn shell_run_dir(&self) -> Option<PathBuf> {
        let dir = self.runtime.as_ref()?.root.join("by-shell").join(&self.instance.shell_id);
        self.create(dir, "runtime")
    }

    pub fn instance_run_dir(&self) -> Option<PathBuf> {
        let dir = self.runtime.as_ref()?.instance(&self.instance.instance_id);
        self.create(dir, "instance runtime")
    }

    /// Lets the instance be found by its shell and its process id.
    pub fn link_run_dir(&self) {
        let (Some(runtime), Some(run_dir)) = (&self.runtime, self.instance_run_dir()) else {
            log!(
                self.logger,
                PATHS,
                Critical,
                "Could not create PID symlink to runtime directory, as the runtime directory could not be created."
            );
            return;
        };
        if let Some(shell_dir) = self.shell_run_dir() {
            self.link(&run_dir, &shell_dir.join(&self.instance.instance_id), "id");
        }
        if let Some(pid_dir) = self.create(runtime.by_pid(), "PID symlink") {
            self.link(&run_dir, &pid_dir.join(self.instance.pid.to_string()), "PID");
        }
    }

    /// Lets the instances of the shell be found by the path of its config.
    pub fn link_path_dir(&self) {
        let (Some(runtime), Some(shell_dir)) = (&self.runtime, self.shell_run_dir()) else {
            log!(
                self.logger,
                PATHS,
                Critical,
                "Could not create path symlink to shell runtime directory, as the shell runtime directory could not \
                 be created."
            );
            return;
        };
        if let Some(path_dir) = self.create(runtime.by_path(), "path symlink") {
            self.link(&shell_dir, &path_dir.join(&self.path_id), "path");
        }
    }

    fn link(&self, target: &Path, link: &Path, what: &str) {
        let (to, at) = (show(target), show(link));
        match link_dir(target, link) {
            Ok(()) => log!(self.logger, PATHS, Debug, "Created {what} symlink {at} to {to}"),
            Err(error) => log!(
                self.logger,
                PATHS,
                Critical,
                "Could not create {what} symlink to {to} at {at} with error code {}: {error}",
                error.raw_os_error().unwrap_or(0)
            ),
        }
    }

    /// Marks the instance as running, and tells others about it.
    pub fn create_lock(&self) -> Option<InstanceLock> {
        let path = self.instance_run_dir()?.join("instance.lock");
        let options = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path);
        let mut file = match options {
            Ok(file) => file,
            Err(error) => {
                log!(self.logger, PATHS, Critical, "Could not create instance lock at {}: {error}", show(&path));
                return None;
            }
        };
        let locked = match filelock::try_lock(&file) {
            Ok(LockResult::Acquired) => file.write_all(&datastream::encode(&self.instance)),
            Ok(LockResult::Contended) => Err(io::ErrorKind::WouldBlock.into()),
            Err(error) => Err(error),
        };
        match locked {
            Ok(()) => {
                log!(self.logger, PATHS, Debug, "Created instance lock at {}", show(&path));
                Some(InstanceLock(file))
            }
            Err(error) => {
                log!(self.logger, PATHS, Critical, "Could not lock instance lock at {}: {error}", show(&path));
                None
            }
        }
    }

    fn app_dir(&self, own: &str, base: PathBuf, app: PathBuf, what: &str) -> PathBuf {
        let dir = match own {
            "" => app.join("by-shell").join(&self.instance.shell_id),
            own => own.replace("$BASE", &to_string(&base)).into(),
        };
        log!(self.logger, PATHS, Debug, "Initialized {what} path: {}", show(&dir));
        _ = self.create(dir.clone(), what);
        // Even if it could not be created: without a path, files would be written in the wrong place.
        dir
    }

    pub fn shell_data_dir(&self) -> PathBuf {
        self.app_dir(&self.overrides.data, self.env.data_home(), self.env.app_data(), "data")
    }

    pub fn shell_state_dir(&self) -> PathBuf {
        self.app_dir(&self.overrides.state, self.env.state_home(), self.env.app_state(), "state")
    }

    pub fn shell_cache_dir(&self) -> PathBuf {
        self.app_dir(&self.overrides.cache, self.env.cache_home(), self.env.app_cache(), "cache")
    }

    /// Where the crash handler keeps its reports of an instance.
    pub fn crash_dir(env: &Env, instance_id: &str) -> PathBuf {
        env.app_cache().join("crashes").join(instance_id)
    }
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    if let Err(error) = fs::remove_file(link)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    std::os::unix::fs::symlink(target.canonicalize()?, link)
}

/// A junction, as creating a symlink takes a privilege on Windows.
#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    _ = fs::remove_dir(link);
    junction::create(target, link)
}

#[cfg(test)]
mod tests {
    use super::path_id;

    #[test]
    fn a_path_is_named_by_its_md5() {
        assert_eq!(path_id("abc"), "900150983cd24fb0d6963f7d28e17f72");
    }
}
