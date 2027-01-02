//! What a worker is started as: the arguments of bubblewrap, which decide what of the host it sees.
//!
//! Ported from `src/sandbox/launcher.cpp` of the C++ dux-qt-runtime.

use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Access, OFlags, StatVfsMountFlags, access, major, minor, statvfs};
use rustix::process::{Pid, PidfdFlags, pidfd_open};

use super::{LaunchRequest, MAX_TASKS, Mount, SYSTEM_DIRS, WORKER_ARGUMENT};
use crate::follow::Copy;
use crate::program::{
    HOST_PROGRAMS_DIR, HOST_PROGRAMS_ONLY, HOST_PROGRAMS_OWN, HOST_PROGRAMS_RUN, RUNTIME_DIR, RUNTIME_FILE, Runtime,
    WORKER_PROGRAM, runtime,
};
use crate::spawn::{CONTROL, PROGRAM, WAYLAND};

const NAME_SERVERS: &str = "/etc/resolv.conf";
/// Where that leads on most systems. The user can have it lead to another of them while the worker runs.
const NAME_SERVERS_OF: [&str; 4] = [
    "/run/systemd/resolve/stub-resolv.conf",
    "/run/systemd/resolve/resolv.conf",
    "/run/NetworkManager/resolv.conf",
    "/run/resolvconf/resolv.conf",
];
const ZONE: &str = "/etc/localtime";
/// What a worker can put in memory through files, in bytes.
const TMP_SIZE: &str = "67108864";
const RUNTIME_SIZE: &str = "16777216";
const HOME_SIZE: &str = "33554432";
const SHM_SIZE: &str = "16777216";
/// How long a probe may take.
const PROBE: Duration = Duration::from_secs(5);

const LIBRARIES: &str = "LD_LIBRARY_PATH";
/// Of the shell's environment, what a worker gets. It starts from an empty one otherwise: no session bus, no compositor,
/// no tokens, and not the variable that makes a process a helper of QtMultimedia instead of a worker.
const VARIABLES: [&str; 39] = [
    "PATH",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_COLLATE",
    "LC_MONETARY",
    "LC_MESSAGES",
    "LC_MEASUREMENT",
    "TZ",
    "NO_COLOR",
    LIBRARIES,
    "QML_IMPORT_PATH",
    "QML2_IMPORT_PATH",
    "NIXPKGS_QT6_QML_IMPORT_PATH",
    "QT_LOGGING_RULES",
    "WAYLAND_DEBUG",
    "QS_ICON_THEME",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
    "XCURSOR_PATH",
    "XCURSOR_THEME",
    "XCURSOR_SIZE",
    "XKB_CONFIG_ROOT",
    "QT_XKB_CONFIG_ROOT",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    // Who and where the user is, by name: code reads these to tell desktops apart and to find its files. None of them is
    // a way to reach anything.
    "USER",
    "LOGNAME",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_DESKTOP",
    "XDG_SESSION_TYPE",
    "DESKTOP_SESSION",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
];
/// Name the driver of the GPU the shell draws on. Without the GPU that driver draws nothing.
const DRIVERS: [&str; 3] = ["VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_ADD_DRIVER_FILES"];

/// How to start one worker, and what it is to confine itself to.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    /// What ended up mounted, for the worker's own second layer of confinement.
    pub read_paths: Vec<PathBuf>,
    pub write_paths: Vec<PathBuf>,
    /// The writable ones that hold nothing of the host's.
    pub fifo_paths: Vec<PathBuf>,
    /// The readable ones that hold what can be written by another path.
    pub data_paths: Vec<PathBuf>,
}

/// What of this machine a plan goes by.
pub(crate) struct Host {
    bubblewrap: PathBuf,
    env: PathBuf,
    runtime: Runtime,
}

/// An error says why there can be no workers. Found out once.
pub(super) fn host() -> &'static Result<Host, String> {
    static HOST: LazyLock<Result<Host, String>> = LazyLock::new(|| {
        if !crate::confine::SUPPORTED {
            return Err("sandboxed workers are not implemented for this architecture".into());
        }
        let bubblewrap = find("bwrap").ok_or("bubblewrap (bwrap) is not installed")?;
        let env = find("env").ok_or("env is not installed")?;
        let runtime = runtime().ok_or("the runtime's own file can't be found")?;
        probe(&bubblewrap)?;
        Ok(Host { bubblewrap, env, runtime })
    });
    &HOST
}

/// `systemd-run`, which can limit a sandbox as a whole.
pub(super) struct Limiter {
    program: PathBuf,
    /// Over the limit the whole sandbox goes, not whichever process the kernel picks. Systemd can do it since 253.
    ends_all: bool,
}

/// `None` if it can't make a transient scope in the user's systemd.
pub(super) fn limiter() -> Option<&'static Limiter> {
    static LIMITER: LazyLock<Option<Limiter>> = LazyLock::new(|| {
        let program = find("systemd-run")?;
        let works = |ends_all: bool| {
            let mut command = Command::new(&program);
            command.args(["--user", "--scope", "--quiet", "--collect", "-p", "MemoryMax=64M", "-p", "TasksMax=16"]);
            command.args(["-p", "MemorySwapMax=0"]);
            if ends_all {
                command.args(["-p", "OOMPolicy=kill"]);
            }
            matches!(run(command.args(["--", "true"])), Ok(Some((status, _))) if status.success())
        };
        let ends_all = [true, false].into_iter().find(|ends_all| works(*ends_all))?;
        Some(Limiter { program, ends_all })
    });
    LIMITER.as_ref()
}

/// A capability in the sandbox's own user namespace, which the worker [limits](crate::confine::limit_watchers) itself with
/// and then drops.
const FOR_LIMITS: [&str; 2] = ["--cap-add", "CAP_SYS_RESOURCE"];

/// Starts an empty sandbox once, which finds a kernel or policy that denies unprivileged user namespaces before a plugin
/// is blamed for it. With every kind of option the real one uses, so a bubblewrap too old for any of them is found.
fn probe(bubblewrap: &Path) -> Result<(), String> {
    let mut command = Command::new(bubblewrap);
    command.args(["--unshare-user", "--unshare-pid", "--unshare-ipc", "--unshare-net", "--ro-bind", "/", "/"]);
    command.args(FOR_LIMITS);
    command.args(["--proc", "/proc", "--dev", "/dev", "--size", "65536", "--tmpfs", "/tmp", "--remount-ro", "/tmp"]);
    match run(command.args(["--", "/proc/self/exe", "--version"])) {
        Ok(Some((status, _))) if status.success() => Ok(()),
        Ok(Some((_, output))) => Err(format!("bubblewrap cannot create a sandbox here: {}", output.trim())),
        Ok(None) => Err("bubblewrap did not start a test sandbox in time".into()),
        Err(error) => Err(format!("bubblewrap cannot be started: {error}")),
    }
}

/// Runs a program that says little. `None` if it took too long.
fn run(command: &mut Command) -> std::io::Result<Option<(ExitStatus, String)>> {
    let (mut output, theirs) = std::io::pipe()?;
    let mut child = command.stdin(Stdio::null()).stdout(theirs.try_clone()?).stderr(theirs).spawn()?;
    let end = Instant::now() + PROBE;
    let ended = pidfd_open(Pid::from_child(&child), PidfdFlags::empty()).and_then(|ended| {
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let left = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
            match poll(&mut [PollFd::new(&ended, PollFlags::IN)], Some(&left)) {
                Err(rustix::io::Errno::INTR) => {}
                result => return result.map(|count| count > 0),
            }
        }
    });
    if !matches!(ended, Ok(true)) {
        let _ = child.kill();
        let _ = child.wait();
        return ended.map(|_| None).map_err(Into::into);
    }
    let status = child.wait()?;
    // Only what is there: something it left running could hold the pipe open.
    rustix::io::ioctl_fionbio(&output, true)?;
    let mut text = vec![0; 4096];
    let count = output.read(&mut text).unwrap_or(0);
    Ok(Some((status, String::from_utf8_lossy(&text[..count]).into_owned())))
}

fn find(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program))
        .find(|file| is_program(file))
}

fn is_program(file: &Path) -> bool {
    file.is_file() && access(file, Access::EXEC_OK).is_ok()
}

/// Absolute, without detours, and text, as the worker is told of it in JSON.
fn is_clean(path: &Path) -> bool {
    path.is_absolute()
        && path.to_str().is_some_and(|text| !text.contains('\0'))
        && path.components().all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
        && path.components().collect::<PathBuf>().as_os_str() == path.as_os_str()
}

fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|info| info.is_symlink())
}

/// Whether no part of `inner` below `parent`, which it is beneath, is a link. A worker that can write to `parent` could
/// have put one there in an earlier run, and bubblewrap follows it.
fn has_no_links(inner: &Path, parent: &Path) -> bool {
    inner.ancestors().take_while(|path| *path != parent).all(|path| !is_link(path))
}

/// Whether it names a camera, one that is not plugged in included.
fn is_camera(path: &Path) -> bool {
    let number = path.to_str().and_then(|path| {
        let name = path.strip_prefix("/dev/")?;
        name.strip_prefix("video").or_else(|| name.strip_prefix("media"))
    });
    number.is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        && path.symlink_metadata().map_or(true, |info| info.file_type().is_char_device())
}

/// Whether a link that a worker could have made is on the way to where a path leads. Links outside of what it can write
/// are followed, and those they lead to are looked at as well.
fn leads_through_link_in(writable: &[PathBuf], path: &Path) -> bool {
    let parts = |path: &Path| path.components().map(|part| part.as_os_str().to_owned()).collect::<VecDeque<_>>();
    let (mut rest, mut current, mut links) = (parts(path), PathBuf::from("/"), 0);
    while let Some(part) = rest.pop_front() {
        if part == ".." {
            current.pop();
            continue;
        }
        // The root of a path replaces what is there.
        let next = current.join(part);
        let Some(target) = Some(&next).filter(|next| is_link(next)).and_then(|next| fs::read_link(next).ok()) else {
            current = next;
            continue;
        };
        links += 1;
        if links > 40 || writable.iter().any(|other| next != *other && next.starts_with(other)) {
            return true;
        }
        let mut before = parts(&target);
        before.append(&mut rest);
        rest = before;
    }
    false
}

/// What a worker may replace with a link before the next launch.
struct Writable {
    paths: Vec<PathBuf>,
    /// The folder that is the worker's home, and the path it has there.
    home: Option<(PathBuf, PathBuf)>,
}

impl Writable {
    /// Why `source` cannot be shown at `target`.
    fn refusal(&self, source: &Path, target: &Path) -> Option<String> {
        for path in self.paths.iter().filter(|path| source != *path && source.starts_with(path)) {
            if !has_no_links(source, path) || !(source.is_file() || source.is_dir()) {
                return Some(format!(
                    "{} is inside {}, which the worker can write, and is a link or missing",
                    source.display(),
                    path.display()
                ));
            }
        }
        if leads_through_link_in(&self.paths, source) {
            return Some(format!("{} leads through a link that the worker could have made", source.display()));
        }
        // Where it goes can be a link as well. A path inside a granted one was looked at above, as the two are the same
        // there.
        let (real, home) = self.home.as_ref()?;
        let place = real.join(target.strip_prefix(home).ok().filter(|rest| !rest.as_os_str().is_empty())?);
        (!has_no_links(&place, real))
            .then(|| format!("the place for {} in the worker's home is a link: {}", target.display(), place.display()))
    }
}

#[derive(Clone)]
struct Shown {
    /// On the host, which can be by way of other links.
    from: PathBuf,
    path: PathBuf,
    writable: bool,
}

#[derive(Default)]
struct Mounts(Vec<Shown>);

impl Mounts {
    fn covers(&self, path: &Path) -> bool {
        self.0.iter().any(|mount| path.starts_with(&mount.path))
    }

    /// Which of the host's files is there because a folder above it is.
    fn inside(&self, path: &Path) -> Option<PathBuf> {
        let above = self.0.iter().filter(|mount| path.starts_with(&mount.path));
        let last = above.max_by_key(|mount| mount.path.as_os_str().len())?;
        let rest = path.strip_prefix(&last.path).ok().filter(|rest| !rest.as_os_str().is_empty())?;
        Some(last.from.join(rest))
    }

    /// Skips what an earlier read only mount already shows.
    fn read(&mut self, path: impl Into<PathBuf>) {
        let path = path.into();
        let covered = |mount: &Shown| !mount.writable && path.starts_with(&mount.path);
        if path.exists() && !self.0.iter().any(covered) {
            self.0.push(Shown { from: path.clone(), path, writable: false });
        }
    }
}

/// The arguments, as they are put together.
#[derive(Default)]
struct Arguments(Vec<OsString>);

impl Arguments {
    fn add<const N: usize>(&mut self, arguments: [&dyn AsRef<OsStr>; N]) {
        self.0.extend(arguments.map(|argument| argument.as_ref().to_owned()));
    }

    fn variable(&mut self, name: &str, value: impl AsRef<OsStr>) {
        self.add([&"--setenv", &name, &value]);
    }
}

/// The nodes NVIDIA's driver talks to for the GPU at a PCI address: its own, not another GPU's.
fn nvidia_devices(address: &OsStr) -> Vec<PathBuf> {
    let information = Path::new("/proc/driver/nvidia/gpus").join(address).join("information");
    let information = fs::read_to_string(information).unwrap_or_default();
    let minors = information.lines().filter_map(|line| line.strip_prefix("Device Minor:"));
    let own = minors.map(|minor| PathBuf::from(format!("/dev/nvidia{}", minor.trim())));
    // It presents in no window without the one for mode setting, see `prefers_cpu`.
    let shared = ["/dev/nvidiactl", "/dev/nvidia-uvm", "/dev/nvidia-uvm-tools", "/dev/nvidia-modeset"];
    let shared = shared.map(PathBuf::from);
    shared.into_iter().chain(own).filter(|device| device.exists()).collect()
}

fn is_nvidia(device: &Path) -> bool {
    fs::read_link(device.join("driver")).is_ok_and(|driver| driver.ends_with("nvidia"))
}

/// Whether a worker draws on the processor although the shell has this GPU. NVIDIA's driver presents in no window without
/// its device for mode setting, and who has that can reach for the screens. It also takes twice the memory in every worker
/// that Mesa's driver for the processor takes, and wakes up all the time. Without that one there is only NVIDIA's.
pub fn prefers_cpu(node: &Path) -> bool {
    let Some(name) = node.file_name() else { return false };
    is_nvidia(&Path::new("/sys/class/drm").join(name).join("device"))
        && software_driver(&driver_dirs(&home())).is_some()
}

/// The GPU the shell draws with, and only what a driver needs to know it by: the render node, never the mode setting
/// one, and that device's own corner of sysfs.
fn show_gpu(node: &Path, arguments: &mut Arguments, read_paths: &mut Vec<PathBuf>) {
    arguments.add([&"--dev-bind", &node, &node]);
    let Ok(info) = node.metadata() else { return };
    let link = PathBuf::from(format!("/sys/dev/char/{}:{}", major(info.rdev()), minor(info.rdev())));
    let Ok(drm) = link.canonicalize() else { return };
    let Ok(device) = drm.join("device").canonicalize() else { return };
    if !device.starts_with("/sys/devices") {
        return;
    }
    arguments.add([&"--ro-bind", &device, &device]);
    arguments.add([&"--symlink", &drm, &link]);
    read_paths.push(device.clone());

    // NVIDIA's driver gives up on Wayland unless the device's mode setting node is there to stat. It does not open it,
    // so what is there is not the node.
    if !is_nvidia(&device) {
        return;
    }
    for entry in fs::read_dir(device.join("drm")).into_iter().flatten().flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(b"card") {
            arguments.add([&"--ro-bind", &"/dev/null", &Path::new("/dev/dri").join(entry.file_name())]);
        }
    }
    for device in nvidia_devices(device.file_name().unwrap_or_default()) {
        arguments.add([&"--dev-bind", &device, &device]);
    }
    // It asks the kernel module if it is loaded before it does anything.
    let module = Path::new("/sys/module/nvidia");
    if module.exists() {
        arguments.add([&"--ro-bind", &module, &module]);
        read_paths.push(module.into());
    }
}

/// The user's home directory, which the worker's own is mounted at.
fn home() -> PathBuf {
    std::env::home_dir().filter(|home| is_clean(home) && home != "/").unwrap_or_else(|| "/tmp/home".into())
}

/// Where Vulkan looks for drivers, as its loader and rune's `icd_search_dirs` go about it.
fn driver_dirs(home: &Path) -> Vec<PathBuf> {
    let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let list = |name, otherwise: &str| {
        std::env::split_paths(&variable(name).unwrap_or_else(|| otherwise.into())).collect::<Vec<_>>()
    };
    let one = |name, otherwise| variable(name).map_or_else(|| home.join(otherwise), PathBuf::from);
    let mut dirs = vec![one("XDG_CONFIG_HOME", ".config")];
    dirs.extend(list("XDG_CONFIG_DIRS", "/etc/xdg"));
    dirs.push("/etc".into());
    dirs.push(one("XDG_DATA_HOME", ".local/share"));
    dirs.extend(list("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
    dirs.push("/run/opengl-driver/share".into());
    dirs.retain(|dir| is_clean(dir));
    dirs.iter().map(|dir| dir.join("vulkan/icd.d")).collect()
}

/// The description of Mesa's driver that draws on the processor, for this architecture.
fn software_driver(dirs: &[PathBuf]) -> Option<PathBuf> {
    let own = if cfg!(target_arch = "powerpc64") { "ppc64le" } else { std::env::consts::ARCH };
    dirs.iter().find_map(|dir| {
        let entries = fs::read_dir(dir).ok()?.flatten().take(256).map(|entry| entry.path());
        entries.into_iter().find(|path| {
            let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
            // `lvp_icd.json`, or with the architecture in between.
            name.strip_prefix("lvp_icd.")
                .and_then(|rest| rest.strip_suffix("json"))
                .is_some_and(|arch| arch.is_empty() || arch.strip_suffix('.') == Some(own))
                && names_a_driver(path)
        })
    })
}

/// Whether rune would take a driver from this description. It passes over all others.
fn names_a_driver(path: &Path) -> bool {
    // A worker can have put something there that never ends, or for which opening it waits.
    let flags = (OFlags::NONBLOCK | OFlags::NOCTTY).bits() as i32;
    let text = File::options().read(true).custom_flags(flags).open(path).and_then(|file| {
        let mut text = Vec::new();
        if file.metadata()?.is_file() {
            file.take(64 << 10).read_to_end(&mut text)?;
        }
        Ok(text)
    });
    let json = text.ok().and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok());
    let Some(json) = json else { return false };
    let of_driver = &json["ICD"];
    let width = if cfg!(target_pointer_width = "64") { "64" } else { "32" };
    of_driver["library_path"].as_str().is_some_and(|path| !path.is_empty())
        && of_driver.get("library_arch").is_none_or(|arch| arch == width)
        && of_driver.get("is_portability_driver").is_none_or(|is| is == false)
}

/// The script that is shown in the place of each host program, one for all workers of the user. Named by what is in it, so
/// that another version of the shell never replaces it with its own. `None` if there is no place for one that can be
/// executed.
fn stand_in_script() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    if !is_clean(&dir) {
        return None;
    }
    let text = format!("#!{HOST_PROGRAMS_RUN}\n");
    let mut hash = DefaultHasher::new();
    hash.write(text.as_bytes());
    let name = format!("dux-sandbox-program-{:016x}", hash.finish());
    let file = dir.join(&name);
    if !file.symlink_metadata().is_ok_and(|info| info.is_file() && info.mode() & 0o777 == 0o500)
        || fs::read(&file).ok()? != text.as_bytes()
    {
        let new = dir.join(format!("{name}.{}", std::process::id()));
        let _ = fs::remove_file(&new);
        let made = fs::write(&new, text)
            .and_then(|()| fs::set_permissions(&new, fs::Permissions::from_mode(0o500)))
            .and_then(|()| fs::rename(&new, &file));
        if made.is_err() {
            let _ = fs::remove_file(&new);
            return None;
        }
    }
    let flags = statvfs(&file).ok()?.f_flag;
    (!flags.contains(StatVfsMountFlags::NOEXEC)).then_some(file)
}

/// What puts a stand-in for each host program into the sandbox: on its PATH, and in the place of the program itself
/// where the sandbox has the host's file.
fn stand_ins(programs: &[String], mounts: &Mounts) -> Vec<OsString> {
    // The first arguments of each that are the shell's, none for all of the program.
    let mut names = BTreeMap::<&str, Vec<&str>>::new();
    let is_simple = |word: &str| {
        !word.is_empty()
            && !word.starts_with(['.', '+'])
            && word.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.+-".contains(&byte))
    };
    for program in programs {
        let (name, argument) = match program.split_once(' ') {
            Some((name, argument)) => (name, Some(argument)),
            None => (program.as_str(), None),
        };
        if !is_simple(name) || argument.is_some_and(|argument| !is_simple(argument)) {
            continue;
        }
        let known = names.get_mut(name);
        if known.is_none() && find(name).is_none() {
            continue;
        }
        match (known, argument) {
            (_, None) => drop(names.insert(name, Vec::new())),
            (None, Some(argument)) => drop(names.insert(name, vec![argument])),
            (Some(known), Some(argument)) if !known.is_empty() => known.push(argument),
            _ => {}
        }
    }
    let mut arguments = Arguments::default();
    if names.is_empty() {
        return arguments.0;
    }

    arguments.add([&"--dir", &HOST_PROGRAMS_DIR, &"--symlink", &WORKER_PROGRAM, &HOST_PROGRAMS_RUN]);
    let script = stand_in_script();
    let mut replaced = Vec::new();
    for (name, only) in names {
        arguments.add([&"--symlink", &WORKER_PROGRAM, &format!("{HOST_PROGRAMS_DIR}/{name}")]);
        for argument in &only {
            arguments.add([&"--dir", &format!("{HOST_PROGRAMS_ONLY}/{name}/{argument}")]);
        }
        let Some(script) = script.as_ref().filter(|_| only.is_empty()) else { continue };
        for dir in SYSTEM_DIRS {
            // Bubblewrap mounts on no link. The file one leads to can have other names, which the stand-in tells apart.
            let Ok(path) = Path::new(dir).join(name).canonicalize() else { continue };
            let shown = (path.starts_with("/usr") || path.starts_with("/bin")) && mounts.covers(&path);
            if !is_program(&path) || replaced.contains(&path) || !shown {
                continue;
            }
            let own = format!("{HOST_PROGRAMS_OWN}{}", path.display());
            arguments.add([&"--ro-bind", &path, &own, &"--ro-bind", &script, &path]);
            replaced.push(path);
        }
    }
    arguments.0
}

/// An error, with a reason, if the request cannot be confined. `gpu` is the render node the worker draws with, or `None`
/// to draw on the processor.
pub(crate) fn plan(request: &LaunchRequest, gpu: Option<&Path>) -> Result<Plan, String> {
    plan_on(host().as_ref().map_err(Clone::clone)?, limiter(), request, gpu)
}

fn plan_on(
    host: &Host,
    limiter: Option<&Limiter>,
    request: &LaunchRequest,
    gpu: Option<&Path>,
) -> Result<Plan, String> {
    for Mount { source, target } in &request.mounts {
        if !is_clean(source) || !is_clean(target) || target == "/" {
            return Err(format!("not a clean absolute path: {} -> {}", source.display(), target.display()));
        }
        if !source.exists() {
            return Err(format!("mount source does not exist: {}", source.display()));
        }
    }
    // The entry may be something only the sandbox has at that path.
    let mounted = request.mounts.iter().rev().find_map(|mount| {
        let rest = request.entry.strip_prefix(&mount.target).ok()?;
        Some(if rest.as_os_str().is_empty() { mount.source.clone() } else { mount.source.join(rest) })
    });
    let entry_on_host = mounted.as_ref().unwrap_or(&request.entry);
    if !is_clean(&request.entry) || !entry_on_host.is_file() {
        return Err(format!("entry is not an absolute path to a file: {}", request.entry.display()));
    }
    for path in request.read_paths.iter().chain(&request.write_paths) {
        if !is_clean(path) {
            return Err(format!("not a clean absolute path: {}", path.display()));
        }
    }
    if let Some(path) = request.device_paths.iter().find(|path| !is_camera(path)) {
        return Err(format!("not a camera device: {}", path.display()));
    }
    if let Some(home) = request.home.as_ref().filter(|home| !is_clean(home) || !home.is_dir()) {
        return Err(format!("home is not an existing directory: {}", home.display()));
    }
    // It would be in the place of all that the sandbox has of its own.
    if request.read_paths.iter().any(|path| path == "/") {
        return Err("not all of the file system can be readable: /".into());
    }
    if let Some(path) = request.write_paths.iter().find(|path| *path == "/" || !path.is_dir()) {
        return Err(format!("writable path is not an existing directory: {}", path.display()));
    }

    // A home of the worker's own at the real path, so that the paths the shell passes mean the same on both sides. Only
    // fonts and icons are shown from the real one.
    let home = home();

    // One that may write all of the user's home reaches whatever a link of its would lead to anyway.
    let writes_home = request.write_paths.iter().any(|path| home.starts_with(path));
    let mut host_writable = if writes_home { Vec::new() } else { request.write_paths.clone() };
    host_writable.extend(request.home.clone());
    for path in host_writable.clone() {
        if let Ok(real) = path.canonicalize()
            && !host_writable.contains(&real)
        {
            host_writable.push(real);
        }
    }
    let writable_now = Writable { paths: host_writable, home: request.home.clone().map(|real| (real, home.clone())) };

    let asked = request.mounts.iter().map(|mount| (&mount.source, &mount.target));
    let asked = asked.chain(request.home.iter().map(|real| (real, &home)));
    let same = request.read_paths.iter().chain(&request.write_paths).map(|path| (path, path));
    if let Some(reason) = asked.chain(same).find_map(|(source, target)| writable_now.refusal(source, target)) {
        return Err(reason);
    }

    let entry_dir = request.entry.parent().unwrap_or(Path::new("/"));
    // By the paths that were given and by where they lead.
    let mut own = request.write_paths.clone();
    own.extend(request.write_paths.iter().chain(&request.home).filter_map(|path| path.canonicalize().ok()));
    let is_its_own = |path: &Path| own.iter().chain(&request.home).any(|own| path.starts_with(own));

    let mut plan = Plan::default();
    let mut all = Arguments::default();
    all.add([&"--unshare-user", &"--unshare-pid", &"--unshare-ipc", &"--unshare-uts", &"--unshare-cgroup-try"]);
    all.add([&"--die-with-parent", &"--new-session", &"--hostname", &"sandbox", &"--chdir", &"/"]);
    if !request.network {
        all.add([&"--unshare-net"]);
    }
    if rustix::process::geteuid().is_root() {
        // One that runs as root would have any other again with the next program it starts.
        all.add([&"--cap-drop", &"ALL"]);
    } else {
        all.add([&FOR_LIMITS[0], &FOR_LIMITS[1]]);
    }

    // Files in a tmpfs are memory, so each has a size.
    all.add([&"--proc", &"/proc", &"--dev", &"/dev", &"--size", &SHM_SIZE, &"--tmpfs", &"/dev/shm"]);
    all.add([&"--size", &TMP_SIZE, &"--tmpfs", &"/tmp"]);
    // Not under /tmp, which a host can share with it.
    all.add([&"--size", &RUNTIME_SIZE, &"--tmpfs", &RUNTIME_DIR]);

    let gpu = gpu.filter(|_| !request.software_renderer);
    if let Some(node) = gpu {
        show_gpu(node, &mut all, &mut plan.read_paths);
    }
    // The worker's Landlock rules already let it use whatever there is in its /dev.
    for path in &request.device_paths {
        all.add([&"--dev-bind-try", path, path]);
    }

    // The system the worker runs on is the host's, read only. Nothing of /home, /run, /var or the rest of /etc comes
    // along.
    let mut mounts = Mounts::default();
    // Bubblewrap mounts nothing on these. What they lead to is there.
    let mut links: Vec<PathBuf> = Vec::new();
    mounts.read("/usr");
    for path in ["/bin", "/sbin", "/lib", "/lib64", "/lib32", "/libx32"] {
        match fs::read_link(path) {
            Ok(target) => {
                all.add([&"--symlink", &target, &path]);
                links.push(path.into());
            }
            Err(_) => mounts.read(path),
        }
    }
    for path in [
        "/etc/fonts",
        "/etc/ld.so.cache",
        "/etc/ld.so.conf",
        "/etc/ld.so.conf.d",
        "/etc/alternatives",
        "/etc/drirc",
        "/etc/static",
        // Where `/etc/localtime` leads on NixOS.
        "/etc/zoneinfo",
        // What a user has installed there.
        "/etc/profiles",
        "/nix/store",
        "/gnu/store",
        "/run/current-system",
        "/run/opengl-driver",
        "/var/cache/fontconfig",
        // Icons of the programs from Flatpak, which are links from the first to the second.
        "/var/lib/flatpak/exports/share",
        "/var/lib/flatpak/app",
    ] {
        mounts.read(path);
    }
    // The drivers themselves are in the system's directories, which are there already.
    let drivers = driver_dirs(&home);
    let software = if gpu.is_none() { software_driver(&drivers) } else { None };
    if gpu.is_some() { drivers } else { software.iter().cloned().collect() }
        .into_iter()
        .for_each(|path| mounts.read(path));

    // Certificates, for a worker that makes TLS connections of its own.
    if request.network || !request.network_hosts.is_empty() {
        for path in [
            "/etc/ssl",
            "/etc/pki",
            "/etc/ca-certificates",
            "/etc/crypto-policies",
            // Where the links in `/etc/ssl` lead on openSUSE.
            "/var/lib/ca-certificates",
        ] {
            mounts.read(path);
        }
    }
    // Shows a copy that is kept as the file is, if there is one that the worker can't change. Gives where it is seen.
    let mut follow = |copy: Option<Copy>| {
        let copy = copy
            .filter(|Copy { dir, .. }| is_clean(dir) && !is_its_own(dir) && writable_now.refusal(dir, dir).is_none())?;
        let dir = Path::new("/").join(copy.dir.file_name()?);
        let file = dir.join(copy.from.file_name()?);
        all.add([&"--ro-bind", &copy.dir, &dir, &"--symlink", &file, &copy.from]);
        plan.read_paths.push(dir);
        links.push(copy.from);
        Some(file)
    };
    // The zone's name is read from where the link leads.
    let has_zone = follow(Copy::time_zone()).is_some();
    let name_servers = if request.network { follow(Copy::name_servers()) } else { None };
    if !has_zone {
        match fs::read_link(ZONE) {
            Ok(target) => {
                all.add([&"--symlink", &target, &ZONE]);
                links.push(ZONE.into());
            }
            Err(_) => mounts.read(ZONE),
        }
    }
    if request.network {
        if name_servers.is_none() {
            mounts.read(NAME_SERVERS);
        }
        for name in ["hosts", "nsswitch.conf", "host.conf", "gai.conf", "services", "protocols"] {
            mounts.read(Path::new("/etc").join(name));
        }
    }
    // A runtime of the system's stays where it is, as it can need libraries that are beside it.
    let is_the_systems =
        mounts.covers(&host.runtime.path) && !is_its_own(&host.runtime.path) && !host.runtime.path.starts_with(&home);

    let mut writable: Vec<PathBuf> = ["/tmp", "/dev/shm", RUNTIME_DIR].map(PathBuf::from).to_vec();
    writable.push(home.clone());
    match &request.home {
        Some(real) => all.add([&"--bind", real, &home]),
        None => all.add([&"--size", &HOME_SIZE, &"--tmpfs", &home]),
    }
    for path in [
        ".fonts",
        ".local/share/fonts",
        ".config/fontconfig",
        ".cache/fontconfig",
        ".icons",
        ".local/share/icons",
        ".nix-profile",
        ".local/state/nix/profile",
        ".guix-profile",
        ".guix-home/profile",
        ".local/share/flatpak/exports/share",
        ".local/share/flatpak/app",
    ] {
        mounts.read(home.join(path));
    }
    if let Some(path) = std::env::var_os("FONTCONFIG_FILE").map(PathBuf::from).filter(|p| is_clean(p) && p.is_file()) {
        mounts.read(path);
    }

    // None of these was asked for, so one the worker may have replaced is left out. One in a path it can write is there
    // already, and must not become executable.
    mounts.0.retain(|mount| {
        writable_now.refusal(&mount.path, &mount.path).is_none()
            && !request.write_paths.iter().any(|path| mount.path.starts_with(path))
    });

    let shown = |path: &Path, writable| {
        let from = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        Shown { from, path: path.to_owned(), writable }
    };
    let mut wanted = Vec::new();
    if mounted.is_none() && writable_now.refusal(entry_dir, entry_dir).is_none() {
        wanted.push(shown(entry_dir, false));
    }
    // A readable path that isn't there is left out.
    let read_paths = request.read_paths.iter().filter(|path| path.exists() && !links.contains(path));
    let read_paths = read_paths.filter(|path| !request.write_paths.contains(path));
    wanted.extend(read_paths.map(|path| shown(path, false)));
    wanted.extend(request.write_paths.iter().map(|path| shown(path, true)));
    let mut granted = placed(wanted, &mut mounts, &links, &writable_now.paths)?;
    // What is read only and in a folder that the worker writes is that there too, also if the folder has another name.
    let its_home = request.home.iter().map(|real| Shown { path: home.clone(), ..shown(real, true) });
    let writes = granted.iter().filter(|mount| mount.writable).cloned().chain(its_home).collect::<Vec<_>>();
    for writes in writes {
        for mount in granted.clone().into_iter().filter(|mount| !mount.writable) {
            let inner = mount.from.strip_prefix(&writes.from).ok().filter(|inner| !inner.as_os_str().is_empty());
            let Some(path) = inner.map(|inner| writes.path.join(inner)) else { continue };
            if granted.iter().all(|other| other.path != path) {
                granted.push(Shown { path, ..mount });
            }
        }
    }
    // The right to run something is that of a file, whatever the path.
    let mut written: Vec<_> = granted.iter().filter(|mount| mount.writable).map(|mount| mount.from.clone()).collect();
    written.extend(request.home.iter().filter_map(|home| home.canonicalize().ok()));
    let holds = |from: &Path| written.iter().any(|path| path.starts_with(from));
    let is_in = |from: &Path| written.iter().any(|path| from.starts_with(path));
    let others = mounts.0.iter().map(|mount| (&mount.from, &mount.path));
    for (from, path) in others.chain(request.mounts.iter().map(|mount| (&mount.source, &mount.target))) {
        if from.canonicalize().is_ok_and(|from| holds(&from) || is_in(&from)) {
            plan.data_paths.push(path.clone());
        }
    }
    // The worker may have made what is in such a folder, and the folders on the way there, the last time.
    let data = granted.iter().filter(|mount| !mount.writable && (holds(&mount.from) || is_in(&mount.from)));
    plan.data_paths.extend(data.map(|mount| mount.path.clone()));
    // Where a link of the user's leads to can be in a folder that the worker writes.
    if let Some(reason) = granted.iter().find_map(|mount| writable_now.refusal(&mount.from, &mount.path)) {
        return Err(reason);
    }
    // Deeper paths later, so a grant inside another is not hidden by it.
    granted.sort_by_key(|mount| mount.path.as_os_str().len());
    mounts.0.extend(granted);

    for mount in &mounts.0 {
        all.add([&if mount.writable { "--bind" } else { "--ro-bind" }, &mount.from, &mount.path]);
        if mount.writable { &mut writable } else { &mut plan.read_paths }.push(mount.path.clone());
    }
    // With all of `/etc` shown, the host's own link is in the place of ours. The worker gets the copy where that leads.
    if let Some(file) = name_servers
        && mounts.covers(Path::new(NAME_SERVERS))
    {
        let mut places = Vec::from(NAME_SERVERS_OF.map(PathBuf::from));
        places.extend(lands(Path::new(NAME_SERVERS), |path| mounts.inside(path)).filter(|at| !places.contains(at)));
        for place in places.iter().filter(|place| !mounts.covers(place)) {
            all.add([&"--symlink", &file, place]);
        }
    }
    for mount in &request.mounts {
        // Bubblewrap can only make the place for it where the sandbox's own file system is, not inside something of the
        // host's.
        let target = &mount.target;
        if mounts.0.iter().any(|other| target.starts_with(&other.path) || other.path.starts_with(target)) {
            return Err(format!("mount target overlaps another path of the sandbox: {}", target.display()));
        }
        all.add([&"--ro-bind", &mount.source, target]);
        plan.read_paths.push(target.clone());
        // A file lands in a directory bubblewrap makes for it, which the worker has to be able to list: a module is found
        // by what its directory holds. One the worker can write to can be listed already, and nothing in it may be run.
        let dir = target.parent().filter(|dir| *dir != "/" && mount.source.is_file());
        if let Some(dir) = dir
            && !plan.read_paths.iter().any(|path| path == dir)
            && !writable.iter().any(|path| dir.starts_with(path))
        {
            plan.read_paths.push(dir.into());
            // It would allow that for all that is below it. The file itself has a right of its own.
            plan.data_paths.push(dir.into());
        }
    }

    all.add([&"--perms", &"0755", &"--ro-bind-data", &PROGRAM.to_string(), &WORKER_PROGRAM]);
    plan.read_paths.push(WORKER_PROGRAM.into());
    let its_file = if is_the_systems { &host.runtime.path } else { Path::new(RUNTIME_FILE) };
    if !is_the_systems {
        all.add([&"--ro-bind", &host.runtime.path, &its_file]);
        plan.read_paths.push(its_file.into());
    }
    let host_programs = if request.host_processes { stand_ins(&request.host_programs, &mounts) } else { Vec::new() };
    let has_stand_ins = !host_programs.is_empty();
    all.0.extend(host_programs);
    if has_stand_ins {
        plan.read_paths.push(HOST_PROGRAMS_DIR.into());
    }
    // What bubblewrap made the places of the mounts in is not the worker's to write, and so not for a program that the
    // shell gives one of its files.
    all.add([&"--remount-ro", &"/"]);

    // A right to a directory reaches what is mounted beneath it.
    let granted = mounts.0.iter().filter(|mount| mount.writable).map(|mount| &mount.path);
    let shared: Vec<_> = granted.chain(request.home.as_ref().map(|_| &home)).collect();
    let holds_shared = |path: &PathBuf| shared.iter().any(|other| other.starts_with(path));
    plan.fifo_paths = writable.iter().filter(|path| !holds_shared(path)).cloned().collect();

    all.add([&"--clearenv"]);
    let own = |name: &&'static str| {
        let value = std::env::var_os(name)?;
        Some((*name, if *name == LIBRARIES { libraries(&value, &writable) } else { value }))
    };
    for (name, value) in VARIABLES.iter().filter_map(own) {
        all.variable(name, value);
    }
    if has_stand_ins {
        let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
        all.variable("PATH", [OsStr::new(HOST_PROGRAMS_DIR), &path].join(OsStr::new(":")));
    }
    all.variable("HOME", &home);
    all.variable("XDG_RUNTIME_DIR", RUNTIME_DIR);
    all.variable("QT_QPA_PLATFORM", if request.offscreen { "offscreen" } else { "wayland" });
    all.variable("WAYLAND_SOCKET", WAYLAND.to_string());
    all.variable("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1");
    all.variable("QS_DISABLE_CRASH_HANDLER", "1");
    // Mesa's layer that picks a GPU would connect to the display on its own, and there is one GPU at most.
    all.variable("NODEVICE_SELECT", "1");
    // The driver runs the shaders it has kept, so each worker has its own, in a home that lasts. One that writes all of the
    // user's home could change the user's anyway. In a home that doesn't last they would only take memory.
    if request.home.is_some() || writes_home {
        all.variable("MESA_SHADER_CACHE_DIR", home.join(".cache"));
    } else {
        all.variable("MESA_SHADER_CACHE_DISABLE", "true");
    }
    if gpu.is_some() {
        for (name, value) in DRIVERS.iter().filter_map(own) {
            all.variable(name, value);
        }
    } else {
        // No other driver is loaded. Shaders run on one thread: a worker's windows are small, and a core for each is not
        // worth the memory.
        if let Some(file) = software {
            all.variable("VK_DRIVER_FILES", &file);
            all.variable("VK_ICD_FILENAMES", &file);
        }
        all.variable("LP_NUM_THREADS", "1");
    }
    all.add([&"--", &WORKER_PROGRAM, &host.runtime.kind, &its_file]);
    all.add([&WORKER_ARGUMENT, &CONTROL.to_string(), &WAYLAND.to_string()]);

    // Bubblewrap stays in the sandbox as process 1, and what it was started with can be read there from /proc.
    // systemd-run needs the real environment, so it is dropped in between.
    let mut before = Arguments::default();
    plan.program = host.env.clone();
    if let Some(limiter) = limiter {
        // systemd-run puts itself in the scope and then becomes the command, so the process tree, the inherited sockets
        // and dying with the shell stay as they are without it.
        before.add([&"--user", &"--scope", &"--quiet", &"--collect", &"-p", &format!("TasksMax={MAX_TASKS}")]);
        let watches = fs::read_to_string("/proc/sys/fs/epoll/max_user_watches").ok();
        if let Some(most) = most_memory(request.memory_limit, watches.and_then(|most| most.trim().parse().ok())) {
            before.add([&"-p", &format!("MemoryMax={most}M"), &"-p", &"MemorySwapMax=0"]);
            if limiter.ends_all {
                before.add([&"-p", &"OOMPolicy=kill"]);
            }
        }
        before.add([&"--", &host.env]);
        plan.program = limiter.program.clone();
    }
    before.add([&"-i", &host.bubblewrap]);
    plan.arguments = before.0;
    plan.arguments.append(&mut all.0);
    plan.write_paths = writable;
    Ok(plan)
}

/// Megabytes for a sandbox that is given this `limit`, or none with 0. The kernel lets all of the user's programs together
/// wait for only so many files with epoll, 4% of the memory's worth, and nothing else keeps a sandbox from taking all
/// of them. Each takes 128 bytes or more.
fn most_memory(limit: u32, watches: Option<u64>) -> Option<u64> {
    const SOME: u64 = 112;
    // Enough to draw without a GPU, and less than all of them take with 4 GB.
    const LEAST: u64 = 96;
    let limit = (limit > 0).then_some(limit.into());
    let watched = watches.map(|watches| (watches.saturating_mul(SOME) >> 20).max(LEAST));
    limit.into_iter().chain(watched).min()
}

/// Where a path leads to in the sandbox, which has only some files of the host: `on_host` says which one is at a place.
/// `None` if that has no end.
fn lands(path: &Path, on_host: impl Fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    let parts = |path: &Path| path.components().rev().map(|part| part.as_os_str().to_owned()).collect::<Vec<_>>();
    let (mut rest, mut place, mut links) = (parts(path), PathBuf::new(), 0);
    while let Some(part) = rest.pop() {
        if part == ".." {
            place.pop();
            continue;
        }
        // Starts over with a root.
        place.push(part);
        if let Some(to) = on_host(&place).and_then(|file| fs::read_link(file).ok()) {
            links += 1;
            if links > 40 {
                return None;
            }
            place.pop();
            rest.append(&mut parts(&to));
        }
    }
    Some(place)
}

/// Where each of `wanted` is to be mounted, as bubblewrap mounts on no link and by way of none: a link in a folder that is
/// shown is there as it is on the host, so what it leads to goes where it leads. A folder that is shown is a folder, also
/// if it is a link on the host. Leaves out of `mounts` what is in one of them anyway. An error if a link that the worker
/// could have made is on the way, which bubblewrap would follow.
fn placed(
    mut wanted: Vec<Shown>,
    mounts: &mut Mounts,
    links: &[PathBuf],
    writable: &[PathBuf],
) -> Result<Vec<Shown>, String> {
    // The outer ones first, as the others can be in them.
    wanted.sort_by_key(|mount| mount.path.as_os_str().len());
    let mut all = Mounts::default();
    // Again with all the others known, as one can also lead into a deeper one.
    for _ in 0..8 {
        let before: Vec<_> = all.0.iter().map(|mount| mount.path.clone()).collect();
        for (at, mount) in wanted.iter().enumerate() {
            let mut others = Mounts(mounts.0.clone());
            others.0.extend(all.0.iter().enumerate().filter(|(other, _)| *other != at).map(|(_, mount)| mount.clone()));
            let its_own = Cell::new(false);
            let on_host = |path: &Path| {
                let file = links.iter().find(|link| *link == path).cloned().or_else(|| others.inside(path))?;
                let is_written = || {
                    let dir = file.parent().and_then(|dir| dir.canonicalize().ok());
                    dir.is_some_and(|dir| writable.iter().any(|path| dir.starts_with(path)))
                };
                its_own.set(its_own.get() || (is_link(&file) && is_written()));
                Some(file)
            };
            let path = lands(&mount.path, on_host).unwrap_or_else(|| mount.path.clone());
            if its_own.get() {
                return Err(format!("{} leads through a link that the worker could have made", mount.path.display()));
            }
            all.0.splice(at..(at + 1).min(all.0.len()), [Shown { path, ..mount.clone() }]);
        }
        mounts.0.retain(|mount| !all.covers(&mount.path));
        if all.0.iter().map(|mount| &mount.path).eq(&before) {
            break;
        }
    }
    // By another way it can be one that the worker writes, which is never executable.
    let written: Vec<_> = all.0.iter().filter(|mount| mount.writable).map(|mount| mount.path.clone()).collect();
    all.0.retain(|mount| mount.writable || !written.contains(&mount.path));
    Ok(all.0)
}

/// Where else a worker looks for libraries, as far as it can't put one there: they are loaded before it confines itself.
fn libraries(value: &OsStr, writable: &[PathBuf]) -> OsString {
    let is_writable = |dir: &Path| writable.iter().any(|path| dir.starts_with(path));
    let safe = |dir: &[u8]| {
        let dir: PathBuf = Path::new(OsStr::from_bytes(dir)).components().collect();
        let real = dir.canonicalize().ok().filter(|real| dir.is_absolute() && !is_writable(real))?;
        // By way of a link that the worker can change, it is named by where that leads now.
        Some(if is_writable(&dir) || leads_through_link_in(writable, &dir) { real } else { dir })
    };
    let kept: Vec<_> = value.as_bytes().split(|byte| b":;".contains(byte)).filter_map(safe).collect();
    kept.iter().map(|dir| dir.as_os_str()).collect::<Vec<_>>().join(OsStr::new(":"))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    struct Setting {
        base: PathBuf,
        outer: PathBuf,
        inner: PathBuf,
    }

    impl Setting {
        fn new(name: &str) -> Self {
            let base = std::env::temp_dir().canonicalize().unwrap();
            let base = base.join(format!("dux-launcher-{name}-{}", std::process::id()));
            let outer = base.join("outer");
            let inner = outer.join("a/inner");
            for dir in [&inner, &base.join("other/inner"), &base.join("plugin")] {
                fs::create_dir_all(dir).unwrap();
            }
            fs::write(base.join("plugin/shell.qml"), "").unwrap();
            fs::write(outer.join("a/shell.qml"), "").unwrap();
            Self { base, outer, inner }
        }

        fn plan(&self, change: impl FnOnce(&mut LaunchRequest)) -> Result<Plan, String> {
            let mut request = LaunchRequest { entry: self.base.join("plugin/shell.qml"), ..LaunchRequest::default() };
            change(&mut request);
            let host =
                Host { bubblewrap: "/usr/bin/bwrap".into(), env: "/usr/bin/env".into(), runtime: runtime().unwrap() };
            plan_on(&host, None, &request, None)
        }
    }

    impl Drop for Setting {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn a_sandbox_never_has_the_memory_to_wait_for_as_many_files_as_the_user_may() {
        // As Linux sets it with 64, 16 and 2 GB.
        let [large, usual, small] = [14_446_525, 3_500_000, 440_000].map(Some);
        assert_eq!(most_memory(1024, large), Some(1024));
        assert_eq!(most_memory(1024, usual), Some(373));
        assert_eq!(most_memory(256, usual), Some(256));
        assert_eq!(most_memory(0, usual), Some(373));
        assert_eq!(most_memory(1024, small), Some(96));
        assert_eq!(most_memory(0, None), None);
    }

    fn place(plan: &Plan, arguments: [&OsStr; 3]) -> Option<usize> {
        plan.arguments.windows(3).position(|some| some == arguments)
    }

    /// Bubblewrap follows links, and a worker can put one in any path it can write, for its next start.
    #[test]
    fn a_link_a_worker_made_shows_it_nothing_else() {
        let setting = Setting::new("links");
        let Setting { base, outer, inner } = &setting;
        let ways: [&dyn Fn(&mut LaunchRequest); 5] = [
            &|request| (request.write_paths, request.read_paths) = (vec![outer.clone()], vec![inner.clone()]),
            &|request| request.write_paths = vec![inner.clone(), outer.clone()],
            &|request| {
                request.write_paths = vec![outer.clone()];
                request.mounts = vec![Mount { source: inner.clone(), target: "/shown".into() }];
            },
            &|request| (request.home, request.read_paths) = (Some(outer.clone()), vec![inner.clone()]),
            &|request| (request.write_paths, request.home) = (vec![outer.clone()], Some(inner.clone())),
        ];
        let allowed = || ways.map(|way| setting.plan(way).is_ok());
        assert_eq!(allowed(), [true; 5]);

        // The user's own links are fine.
        symlink(outer, base.join("alias")).unwrap();
        let alias = setting.plan(|request| {
            request.write_paths = vec![base.join("alias")];
            request.read_paths = vec![base.join("alias/a/inner")];
        });
        assert!(alias.is_ok(), "{alias:?}");

        // The last part is a link, then one in the middle, then the path is missing.
        fs::rename(inner, outer.join("a/moved")).unwrap();
        symlink(base.join("other/inner"), inner).unwrap();
        assert_eq!(allowed(), [false; 5]);
        fs::rename(outer.join("a"), outer.join("b")).unwrap();
        symlink(base.join("other"), outer.join("a")).unwrap();
        assert_eq!(allowed(), [false; 5]);
        fs::remove_file(outer.join("a")).unwrap();
        assert!(setting.plan(ways[0]).is_err());

        // A home that is kept can hold a link where a path of the user's home goes.
        let project = std::env::home_dir().unwrap().join("project");
        let kept = Writable { paths: Vec::new(), home: Some((base.join("other"), std::env::home_dir().unwrap())) };
        assert!(kept.refusal(Path::new("/usr"), &project).is_none());
        symlink("/nowhere", base.join("other/project")).unwrap();
        assert!(kept.refusal(Path::new("/usr"), &project).is_some());
    }

    #[test]
    fn the_code_of_a_plugin_stays_read_only_in_a_folder_it_can_write() {
        let setting = Setting::new("nested");
        let Setting { outer, .. } = &setting;
        let plan = setting.plan(|request| {
            request.entry = outer.join("a/shell.qml");
            request.write_paths = vec![outer.clone()];
        });
        let plan = plan.unwrap();
        let writes = place(&plan, ["--bind".as_ref(), outer.as_ref(), outer.as_ref()]);
        let code = outer.join("a");
        let reads = place(&plan, ["--ro-bind".as_ref(), code.as_ref(), code.as_ref()]);
        assert!(writes.is_some() && reads > writes, "{writes:?} {reads:?}");
        // The same where that folder is its home.
        let kept = setting.plan(|request| {
            request.entry = outer.join("a/shell.qml");
            request.home = Some(outer.clone());
        });
        let (kept, home) = (kept.unwrap(), home());
        let writes = place(&kept, ["--bind".as_ref(), outer.as_ref(), home.as_ref()]);
        let reads = place(&kept, ["--ro-bind".as_ref(), code.as_ref(), home.join("a").as_ref()]);
        assert!(writes.is_some() && reads > writes, "{writes:?} {reads:?}");
        // What is made in it is there for the host as well, which a named pipe could hold up.
        assert!(plan.fifo_paths.iter().any(|path| path == Path::new("/dev/shm")));
        assert!(!plan.fifo_paths.contains(outer));
    }

    #[test]
    fn what_starts_before_a_worker_is_confined_is_nowhere_it_can_write() {
        let setting = Setting::new("start");
        let Setting { base, outer, inner } = &setting;
        let started = |path: &Path| {
            let (bubblewrap, env) = ("/usr/bin/bwrap".into(), "/usr/bin/env".into());
            let host = Host { bubblewrap, env, runtime: Runtime { kind: "program", path: path.into() } };
            let entry = base.join("plugin/shell.qml");
            let request = LaunchRequest { entry, home: Some(outer.clone()), ..LaunchRequest::default() };
            let plan = plan_on(&host, None, &request, None).unwrap();
            let at = plan.arguments.iter().rposition(|argument| argument == WORKER_PROGRAM).unwrap();
            let is_mounted = place(&plan, ["--ro-bind".as_ref(), path.as_ref(), RUNTIME_FILE.as_ref()]).is_some();
            (PathBuf::from(&plan.arguments[at + 2]), is_mounted)
        };
        let users = base.join("runtime");
        fs::write(&users, "").unwrap();
        assert_eq!(started(&users), (RUNTIME_FILE.into(), true));
        // Libraries beside it are found there.
        let systems = Path::new("/usr/bin/env");
        assert_eq!(started(systems), (systems.into(), false));

        let other = base.join("other");
        let [to_own, to_other, own_to_other] = [base.join("to-own"), base.join("to-other"), inner.join("link")];
        for (to, link) in [(inner, &to_own), (&other, &to_other), (&other, &own_to_other)] {
            symlink(to, link).unwrap();
        }
        let [own, other, to_own, to_other, own_to_other] =
            [inner, &other, &to_own, &to_other, &own_to_other].map(|path| path.to_str().unwrap());
        let given = format!("{own}:{other}/;{to_own}:relative::{other}/missing:{to_other}:{own_to_other}");
        let kept = format!("{other}:{to_other}:{other}");
        assert_eq!(libraries(given.as_ref(), std::slice::from_ref(outer)), *kept);
    }

    #[test]
    fn a_link_into_the_home_of_a_worker_leads_to_nothing_it_made() {
        let setting = Setting::new("kept");
        let Ok(home) = home().canonicalize() else { return };
        // In the user's real home, as the worker's own is seen there. Nothing of it is changed but this.
        let given = home.join(format!(".dux-launcher-{}", std::process::id()));
        fs::create_dir_all(given.join("real/data")).unwrap();
        fs::create_dir(given.join("shown")).unwrap();
        symlink("../real/data", given.join("shown/data")).unwrap();
        let plan = || {
            setting.plan(|request| {
                request.home = Some(setting.inner.clone());
                request.read_paths = vec![given.join("shown")];
                request.write_paths = vec![given.join("shown/data")];
            })
        };
        let first = plan().map(|plan| plan.write_paths.contains(&given.join("real/data")));
        let own = setting.inner.join(given.file_name().unwrap());
        fs::create_dir_all(own.join("real")).unwrap();
        symlink("/usr", own.join("real/data")).unwrap();
        let second = plan();
        fs::remove_dir_all(&given).unwrap();
        assert_eq!(first, Ok(true));
        assert!(second.unwrap_err().contains("is a link"));
    }

    #[test]
    fn what_follows_the_system_can_be_asked_for_too() {
        let setting = Setting::new("follows");
        let plan = setting.plan(|request| {
            request.network = true;
            request.read_paths = [NAME_SERVERS, ZONE, "/bin"].map(PathBuf::from).to_vec();
        });
        let plan = plan.unwrap();
        for path in [NAME_SERVERS, ZONE, "/bin"] {
            let links = plan.arguments.windows(3).filter(|a| a[0] == "--symlink" && a[2] == path).count();
            let mounts = plan.arguments.windows(3).filter(|a| a[0] == "--ro-bind" && a[2] == path).count();
            assert!(links + mounts <= 1, "{path} has two things in its place");
        }
        // With all of `/etc` the system's own link is there, which can lead to another of its files later.
        let all = setting.plan(|request| (request.network, request.read_paths) = (true, vec!["/etc".into()])).unwrap();
        let has = |place: &str| all.arguments.windows(3).any(|a| a[0] == "--symlink" && a[2] == *place);
        assert!(!Path::new(NAME_SERVERS).exists() || NAME_SERVERS_OF.iter().all(|place| has(place)));

        // As where a link in `/etc` leads to a folder in `/run` by way of another.
        let base = setting.base.join("system");
        let (etc, run) = (base.join("etc"), base.join("run"));
        [&etc, &run].into_iter().for_each(|dir| fs::create_dir_all(dir).unwrap());
        fs::write(run.join("servers"), "").unwrap();
        symlink("../run", etc.join("run")).unwrap();
        symlink("run/servers", etc.join("resolv.conf")).unwrap();
        let out = |shown: &Path| {
            let place = lands(&etc.join("resolv.conf"), |path| {
                (path != shown && path.starts_with(shown)).then(|| path.to_owned())
            });
            place.filter(|place| !place.starts_with(shown))
        };
        assert_eq!(out(&etc), Some(run.join("servers")));
        assert_eq!(out(&run), Some(etc.join("resolv.conf")));
        assert_eq!(out(&base), None);
        // What makes the folder may start later.
        fs::remove_dir_all(&run).unwrap();
        assert_eq!(out(&etc), Some(run.join("servers")));
    }

    #[test]
    fn what_a_link_in_a_shown_folder_leads_to_goes_where_it_is() {
        let setting = Setting::new("shown");
        let base = &setting.base;
        let (config, real) = (base.join("config"), base.join("real"));
        fs::create_dir_all(real.join("worker")).unwrap();
        fs::write(real.join("worker/shell.qml"), "").unwrap();
        fs::create_dir(&config).unwrap();
        symlink(&real, config.join("shell")).unwrap();
        let entry = config.join("shell/worker");
        // What is read only and what the worker can write, of the folders here.
        let places = |read: &[&Path], write: &[&Path]| {
            let plan = setting.plan(|request| {
                request.entry = entry.join("shell.qml");
                request.read_paths = read.iter().map(PathBuf::from).collect();
                request.write_paths = write.iter().map(PathBuf::from).collect();
            });
            let plan = plan.unwrap();
            [plan.read_paths, plan.write_paths].map(|all| {
                all.into_iter().filter_map(|path| path.strip_prefix(base).ok().map(PathBuf::from)).collect::<Vec<_>>()
            })
        };
        let paths = |all: &[&str]| all.iter().map(PathBuf::from).collect::<Vec<_>>();
        let (shell, data) = (config.join("shell"), real.join("worker/data"));
        fs::create_dir(&data).unwrap();
        assert_eq!(places(&[], &[]), [paths(&["config/shell/worker"]), paths(&[])]);
        assert_eq!(places(&[&config], &[]), [paths(&["config", "real/worker"]), paths(&[])]);
        // A link that is shown itself is a folder there. The code stays read only in it.
        assert_eq!(places(&[], &[&shell]), [paths(&["config/shell/worker"]), paths(&["config/shell"])]);
        assert_eq!(
            places(&[], &[&real]),
            [paths(&["real/worker", "config/shell/worker"]), paths(&["real"])],
            "the code can be written by another name"
        );
        // What a link that is shown leads to there isn't what the same words lead to on the host.
        symlink("../state", real.join("state")).unwrap();
        fs::create_dir(base.join("state")).unwrap();
        fs::create_dir(base.join("more")).unwrap();
        symlink(&real, base.join("more/shell")).unwrap();
        let plan = setting.plan(|request| {
            request.read_paths = vec![base.join("more/shell")];
            request.write_paths = vec![base.join("more/shell/state")];
        });
        let plan = plan.unwrap();
        let state = [&base.join("state"), &base.join("more/state")];
        assert!(place(&plan, ["--bind".as_ref(), state[0].as_ref(), state[1].as_ref()]).is_some());
        // There it can lead through a folder that the worker writes, which has put a link in it.
        let other = base.join("more/state");
        fs::create_dir(&other).unwrap();
        fs::create_dir(base.join("state/shell")).unwrap();
        symlink("../state/shell", real.join("moved")).unwrap();
        let moved = || {
            setting.plan(|request| {
                request.read_paths = vec![base.join("more/shell")];
                request.write_paths = vec![other.clone(), base.join("more/shell/moved")];
            })
        };
        assert!(moved().is_ok());
        symlink("/usr", other.join("shell")).unwrap();
        assert!(moved().unwrap_err().contains("could have made"));
        // The same if that folder is its home, which it can read by its own name too.
        let kept = setting.plan(|request| {
            request.home = Some(other.clone());
            request.read_paths = vec![base.join("more/shell"), other.clone()];
            request.write_paths = vec![base.join("more/shell/moved")];
        });
        assert!(kept.unwrap_err().contains("could have made"));
        // Nothing that the worker writes runs by another name.
        let plan = setting.plan(|request| {
            let mount = |source: PathBuf, target: &str| Mount { source, target: target.into() };
            request.mounts =
                vec![mount(real.clone(), "/plugin/its"), mount(real.join("worker/shell.qml"), "/plugin/shell.qml")];
            request.write_paths = vec![real.join("worker/data")];
        });
        assert_eq!(plan.unwrap().data_paths, paths(&["/plugin/its", "/plugin"]));
        let plan = setting.plan(|request| {
            request.read_paths = vec![real.clone()];
            request.write_paths = vec![shell.join("worker/data")];
        });
        assert!(plan.unwrap().data_paths.contains(&real));
        // Nor what it can have put in the place of something that it only reads.
        let plan = setting.plan(|request| {
            request.read_paths = vec![real.join("worker")];
            request.write_paths = vec![real.clone()];
        });
        assert!(plan.unwrap().data_paths.contains(&real.join("worker")));
        let inside = shell.join("worker/data");
        let expected = [paths(&["config/shell", "config/shell/worker"]), paths(&["config/shell/worker/data"])];
        assert_eq!(places(&[&shell], &[&inside]), expected);
        let expected = [paths(&["config", "real/worker"]), paths(&["real/worker/data"])];
        assert_eq!(places(&[&config], &[&inside]), expected);
        // Given in any order, and by way of each other.
        let expected = [paths(&["real", "config", "real/worker"]), paths(&["real/worker/data"])];
        assert_eq!(places(&[&inside, &real, &config], &[&data]), expected);
        // The system's folders are shown without being asked for.
        let vi = Path::new("/usr/bin/sh");
        let to = vi.canonicalize().unwrap();
        let plan = setting.plan(|request| request.read_paths = vec![vi.into()]).unwrap();
        assert!(plan.read_paths.contains(&to) && (to == vi || !plan.read_paths.contains(&vi.into())));
        assert!(setting.plan(|request| request.read_paths = vec!["/".into()]).is_err());
    }

    #[test]
    fn only_cameras_are_given_as_devices() {
        let setting = Setting::new("devices");
        let allowed = |path: &str| setting.plan(|request| request.device_paths = vec![path.into()]).is_ok();
        assert!(allowed("/dev/video987") && allowed("/dev/media987"));
        for path in ["/dev/sda", "/dev/video", "/dev/video0/../sda", "/dev/video1x", "/tmp/video0", "/dev/dri/card0"] {
            assert!(!allowed(path), "{path}");
        }
    }

    /// The environment holds tokens and the session's sockets. The one of bubblewrap can be read from the sandbox.
    #[test]
    fn nothing_starts_with_the_environment_of_the_shell() {
        let setting = Setting::new("variables");
        let plan = setting.plan(|_| {}).unwrap();
        assert_eq!(plan.arguments[..2], [OsString::from("-i"), "/usr/bin/bwrap".into()]);
        let first = |wanted: &str| plan.arguments.iter().position(|argument| argument == wanted);
        assert!(first("--clearenv").is_some() && first("--clearenv") < first("--setenv"));
        // This would make it a helper of QtMultimedia, which runs before anything is confined.
        assert!(!VARIABLES.iter().any(|name| name.contains("GSTREAMER")));
    }
    #[test]
    fn shaders_are_kept_in_a_home_that_lasts() {
        let setting = Setting::new("shaders");
        let keeps = |change: &dyn Fn(&mut LaunchRequest)| {
            let plan = setting.plan(change).unwrap();
            !plan.arguments.iter().any(|a| a == "MESA_SHADER_CACHE_DISABLE")
        };
        assert!(!keeps(&|_| {}));
        assert!(keeps(&|request| request.home = Some(setting.inner.clone())));
        assert!(keeps(&|request| request.write_paths = vec![std::env::home_dir().unwrap()]));
    }
    #[test]
    fn a_driver_that_vulkan_would_pass_over_hides_none_behind_it() {
        let setting = Setting::new("drivers");
        let dirs = ["broken", "foreign", "system"].map(|name| setting.base.join(name));
        let [broken, foreign, system] = dirs.each_ref().map(|dir| {
            fs::create_dir(dir).unwrap();
            dir.join("lvp_icd.json")
        });
        fs::write(&broken, "{").unwrap();
        let width = if cfg!(target_pointer_width = "64") { 32 } else { 64 };
        let text = format!(r#"{{ "ICD": {{ "library_path": "libvulkan_lvp.so", "library_arch": "{width}" }} }}"#);
        fs::write(&foreign, text).unwrap();
        fs::write(&system, r#"{ "ICD": { "library_path": "libvulkan_lvp.so" } }"#).unwrap();
        // Opening it would wait for ever.
        fs::remove_file(&broken).unwrap();
        rustix::fs::mknodat(rustix::fs::CWD, &broken, rustix::fs::FileType::Fifo, rustix::fs::Mode::RWXU, 0).unwrap();
        assert_eq!(software_driver(&dirs), Some(system));
    }
}
