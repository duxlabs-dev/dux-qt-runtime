//! What a worker may still do once it has confined itself. Bubblewrap has already given it its own mount, pid, ipc and
//! (without the network grant) network namespaces. This is the second layer, applied by the worker's own trusted start
//! before anything of a plugin loads.
//!
//! Ported from `src/sandbox/confine.cpp` of the C++ dux-qt-runtime.
#![allow(unsafe_code)]

use std::ffi::c_int;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags};
use rustix::io::{Errno, FdFlags, fcntl_setfd};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use rustix::thread::{CapabilitySet, CapabilitySets, capabilities, set_capabilities};

/// Whether the syscall filter exists for this architecture.
pub const SUPPORTED: bool = cfg!(any(
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "riscv64",
    target_arch = "loongarch64",
    all(target_arch = "powerpc64", target_endian = "little"),
));

#[derive(Debug, Default)]
pub struct Confinement {
    /// Readable and executable.
    pub read_paths: Vec<PathBuf>,
    /// Readable and writable, never executable.
    pub write_paths: Vec<PathBuf>,
    /// The writable ones where a named pipe can be made: only the worker opens files there. A program outside that opened
    /// one would wait on the worker.
    pub fifo_paths: Vec<PathBuf>,
    /// The readable ones that hold what can be written by another path, so that nothing in them may be run.
    pub data_paths: Vec<PathBuf>,
    pub network: bool,
    /// The port on the worker's own loopback that leads to the shell's proxy. It is the one place a worker without the
    /// network can connect to.
    pub proxy_port: Option<u16>,
    /// Megabytes of private writable memory, 0 for no limit.
    pub memory_limit: u32,
    /// Processes and threads together, 0 for no limit of the worker's own.
    pub task_limit: u32,
    /// Whether it may ask the kernel for a watcher of files, which it has [limits](limit_watchers) for then.
    pub may_watch: bool,
}

/// The file a process was started with under this number. Each can be taken once.
pub fn inherited(number: RawFd) -> Option<OwnedFd> {
    if number < 3 {
        return None;
    }
    // SAFETY: only asks for the flags of a number, which doesn't have to be open.
    if unsafe { libc::fcntl(number, libc::F_GETFD) } == -1 {
        return None;
    }
    // SAFETY: it is open, and the start of a worker takes each number it was told once, before anything else opens files.
    let file = unsafe { OwnedFd::from_raw_fd(number) };
    // Nothing the worker starts gets it.
    fcntl_setfd(&file, FdFlags::CLOEXEC).ok()?;
    Some(file)
}

/// Closes all files but the first three and these, which are in order.
pub fn close_others(kept: &[RawFd]) -> io::Result<()> {
    let mut from = 3;
    for end in kept.iter().copied().chain([c_int::MAX]) {
        if from < end {
            // SAFETY: at the start of a worker nothing else holds files, and those it does hold are left out.
            let result = unsafe { libc::syscall(libc::SYS_close_range, from, end - 1, 0) };
            if result == -1 {
                return close_each(kept);
            }
        }
        from = end.saturating_add(1);
    }
    Ok(())
}

/// Before Linux 5.9, or where that is forbidden.
fn close_each(kept: &[RawFd]) -> io::Result<()> {
    let open =
        std::fs::read_dir("/proc/self/fd")?.map(|file| Ok(file?.file_name().to_str().and_then(|n| n.parse().ok())));
    for number in open.collect::<io::Result<Vec<Option<RawFd>>>>()?.into_iter().flatten() {
        if number > 2 && !kept.contains(&number) {
            // SAFETY: as above. The list's own file is closed by now, which is an error that changes nothing.
            unsafe { libc::close(number) };
        }
    }
    Ok(())
}

/// For as long as there is one thread, as at the start of a worker. Fails with more.
pub fn set_variable(name: &str, value: &str) -> Result<(), String> {
    if threads() != Some(1) {
        return Err("it has other threads".into());
    }
    // SAFETY: no other thread can be reading the environment.
    unsafe { std::env::set_var(name, value) };
    Ok(())
}

/// The most files that a process of a worker has open.
const FILES: u64 = 512;

/// Number of threads in the process.
pub fn threads() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| line.strip_prefix("Threads:"))?.trim().parse().ok()
}

/// Whether the running kernel is this version or a later one.
fn kernel_at_least(wanted: (u32, u32)) -> bool {
    let name = rustix::system::uname();
    let mut numbers = name.release().to_bytes().split(|byte| !byte.is_ascii_digit());
    let mut next = || str::from_utf8(numbers.next()?).ok()?.parse().ok();
    next().zip(next()).is_some_and(|version: (u32, u32)| version >= wanted)
}

/// Limits how many watchers of files the worker has and how much they watch. The kernel counts both for all of the user's
/// programs together, and they could watch nothing any more once it had taken all. Only the worker's own user namespace is
/// limited, which takes a capability in it that bubblewrap starts the worker with. `false` if it isn't there, as where
/// AppArmor takes it away.
pub fn limit_watchers() -> bool {
    let limits = [("instances", 8), ("watches", 2048)];
    limits.iter().all(|(of, most)| std::fs::write(format!("/proc/sys/user/max_inotify_{of}"), most.to_string()).is_ok())
}

fn drop_capabilities() -> rustix::io::Result<()> {
    let none = CapabilitySet::empty();
    let none = CapabilitySets { effective: none, permitted: none, inheritable: none };
    // Some containers refuse to set them, even to what they are.
    if capabilities(None)? == none { Ok(()) } else { set_capabilities(None, none) }
}

/// The first half of confining the calling process, for good: no capabilities, no new privileges, limits, and Landlock, which only binds
/// the calling thread and what it starts afterwards. Returns Landlock's version, 0 when the kernel has none. After an
/// error nothing may be loaded.
pub fn confine_files(confinement: &Confinement) -> Result<u32, String> {
    rustix::thread::set_no_new_privs(true).map_err(|error| format!("no_new_privs: {error}"))?;
    drop_capabilities().map_err(|error| format!("capabilities: {error}"))?;
    let limit = |resource, most: u64| setrlimit(resource, Rlimit { current: Some(most), maximum: Some(most) });
    let _ = limit(Resource::Core, 0);
    // Of these too there are only so many for all of the user's programs: signals that wait, and with them timers, and
    // messages in queues.
    let _ = limit(Resource::Sigpending, 1024);
    let _ = limit(Resource::Msgqueue, 0);
    // What a socket sends without copying counts as locked for the user, not for the program.
    let _ = limit(Resource::Memlock, 64 << 10);
    // The kernel counts the files that are on their way through sockets for all of the user's programs together, and lets
    // none of them send more once there are as many as its own limit, which is 1024 for most.
    let now = getrlimit(Resource::Nofile);
    let [current, maximum] = [now.current, now.maximum].map(|most| Some(most.unwrap_or(FILES).min(FILES)));
    setrlimit(Resource::Nofile, Rlimit { current, maximum })
        .map_err(|error| format!("limit of open files: {error}"))?;
    // Counted for the worker's own user namespace from Linux 5.14 on. Before that it counts everything the user runs, and
    // would stop the worker at once.
    if confinement.task_limit > 0 && kernel_at_least((5, 14)) {
        let _ = limit(Resource::Nproc, confinement.task_limit.into());
    }
    if confinement.memory_limit > 0 {
        let bytes = u64::from(confinement.memory_limit) << 20;
        limit(Resource::Data, bytes).map_err(|error| format!("memory limit: {error}"))?;
    }
    landlock::apply(confinement)
}

/// The second half: the syscall filter, on every thread.
pub fn confine_syscalls(confinement: &Confinement) -> Result<(), String> {
    // The kernel takes no filter from a process without it.
    rustix::thread::set_no_new_privs(true).map_err(|error| format!("no_new_privs: {error}"))?;
    filter::apply(confinement)
}

mod landlock {
    use super::*;

    const RULE_PATH_BENEATH: c_int = 1;
    const RULE_NET_PORT: c_int = 2; // ABI 4
    const CREATE_RULESET_VERSION: u32 = 1;

    const EXECUTE: u64 = 1 << 0;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const READ_DIR: u64 = 1 << 3;
    const REMOVE_DIR: u64 = 1 << 4;
    const REMOVE_FILE: u64 = 1 << 5;
    const MAKE_DIR: u64 = 1 << 7;
    const MAKE_REG: u64 = 1 << 8;
    const MAKE_FIFO: u64 = 1 << 10;
    const MAKE_SYM: u64 = 1 << 12;
    const REFER: u64 = 1 << 13; // ABI 2
    const TRUNCATE: u64 = 1 << 14; // ABI 3
    const IOCTL_DEV: u64 = 1 << 15; // ABI 5
    /// All that the first ABI can refuse: those above and the making of device nodes and sockets.
    const ABI_1: u64 = (1 << 13) - 1;

    const BIND_TCP: u64 = 1 << 0; // ABI 4
    const CONNECT_TCP: u64 = 1 << 1; // ABI 4
    const SCOPE_ABSTRACT_UNIX_SOCKET: u64 = 1 << 0; // ABI 6
    const SCOPE_SIGNAL: u64 = 1 << 1; // ABI 6

    const READ: u64 = EXECUTE | READ_FILE | READ_DIR;
    /// No execution and no device nodes: what a worker can write, it cannot run.
    const WRITE: u64 = READ_FILE
        | READ_DIR
        | WRITE_FILE
        | REMOVE_DIR
        | REMOVE_FILE
        | MAKE_DIR
        | MAKE_REG
        | MAKE_SYM
        | REFER
        | TRUNCATE;
    const DEVICES: u64 = READ_FILE | READ_DIR | WRITE_FILE | IOCTL_DEV;
    /// What a file that is no directory can have.
    const FILE: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | IOCTL_DEV;

    #[repr(C)]
    struct RulesetAttr {
        fs: u64,
        net: u64,
        scoped: u64,
    }

    #[repr(C, packed)]
    struct PathBeneathAttr {
        allowed: u64,
        parent: c_int,
    }

    #[repr(C)]
    struct NetPortAttr {
        allowed: u64,
        port: u64,
    }

    struct Ruleset(OwnedFd);

    impl Ruleset {
        fn allow_path(&self, path: &Path, access: u64) -> io::Result<()> {
            let file = match rustix::fs::open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) {
                Ok(file) => file,
                // A path the sandbox does not have needs no rule.
                Err(Errno::NOENT | Errno::NOTDIR | Errno::ACCESS) => return Ok(()),
                Err(error) => return Err(error.into()),
            };
            let add = |allowed| {
                let rule = PathBeneathAttr { allowed, parent: file.as_raw_fd() };
                let (rules, rule) = (self.0.as_raw_fd(), &raw const rule);
                // SAFETY: the kernel reads a struct of this kind, and both files are open.
                done(unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules, RULE_PATH_BENEATH, rule, 0) })
            };
            match add(access) {
                // A file given rights that only directories have.
                Err(error) if error.raw_os_error() == Some(libc::EINVAL) => add(access & FILE),
                result => result,
            }
        }

        fn allow_port(&self, port: u16) -> io::Result<()> {
            let rule = NetPortAttr { allowed: CONNECT_TCP, port: port.into() };
            let (rules, rule) = (self.0.as_raw_fd(), &raw const rule);
            // SAFETY: the kernel reads a struct of this kind, and the file is open.
            done(unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules, RULE_NET_PORT, rule, 0) })
        }
    }

    fn done(result: libc::c_long) -> io::Result<()> {
        if result == -1 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }

    fn version() -> u32 {
        let (none, size) = (std::ptr::null::<RulesetAttr>(), 0usize);
        // SAFETY: with this flag the kernel takes no struct and only returns its version.
        let version = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, none, size, CREATE_RULESET_VERSION) };
        u32::try_from(version).unwrap_or(0)
    }

    pub fn apply(confinement: &Confinement) -> Result<u32, String> {
        let abi = version();
        if abi == 0 {
            // Not built into this kernel, or not enabled. The namespaces and the syscall filter still hold.
            return Ok(0);
        }
        let since = |version, flags| if abi >= version { flags } else { 0 };
        let handled = ABI_1 | since(2, REFER) | since(3, TRUNCATE) | since(5, IOCTL_DEV);
        let attributes = RulesetAttr {
            fs: handled,
            net: if confinement.network { 0 } else { since(4, BIND_TCP | CONNECT_TCP) },
            scoped: since(6, SCOPE_ABSTRACT_UNIX_SOCKET | SCOPE_SIGNAL),
        };
        // As much of it as that version knows.
        let size = (1 + usize::from(abi >= 4) + usize::from(abi >= 6)) * size_of::<u64>();
        let attributes = &raw const attributes;
        // SAFETY: the struct is at least as long as the size says.
        let rules = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, attributes, size, 0) };
        let failed = |step, error: io::Error| format!("landlock_{step}: {error}");
        done(rules).map_err(|error| failed("create_ruleset", error))?;
        // SAFETY: a new file that the kernel just opened for this process.
        let rules = Ruleset(unsafe { OwnedFd::from_raw_fd(rules as RawFd) });

        let add = || {
            for path in &confinement.read_paths {
                // A right to a directory reaches everything beneath it, a writable path among that.
                let holds_writable = confinement.write_paths.iter().any(|writable| writable.starts_with(path))
                    || confinement.data_paths.contains(path);
                rules.allow_path(path, READ & handled & if holds_writable { !EXECUTE } else { !0 })?;
            }
            for path in &confinement.write_paths {
                rules.allow_path(path, WRITE & handled)?;
            }
            for path in &confinement.fifo_paths {
                rules.allow_path(path, MAKE_FIFO)?;
            }
            rules.allow_path(Path::new("/dev"), DEVICES & handled)?;
            // Only there when the worker has a GPU, and then only that device's own directory.
            rules.allow_path(Path::new("/sys"), READ_FILE | READ_DIR)?;
            rules.allow_path(Path::new("/proc"), READ_FILE | READ_DIR)?;
            match confinement.proxy_port {
                Some(port) if abi >= 4 && !confinement.network => rules.allow_port(port),
                _ => Ok(()),
            }
        };
        add().map_err(|error| failed("add_rule", error))?;
        // SAFETY: only takes rights from this thread.
        done(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, rules.0.as_raw_fd(), 0) })
            .map_err(|error| failed("restrict_self", error))?;
        Ok(abi)
    }
}

#[cfg(not(any(
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "riscv64",
    target_arch = "loongarch64",
    all(target_arch = "powerpc64", target_endian = "little"),
)))]
mod filter {
    pub fn apply(_: &super::Confinement) -> Result<(), String> {
        Err("no syscall filter for this architecture".into())
    }
}

#[cfg(any(
    target_arch = "x86_64",
    target_arch = "aarch64",
    target_arch = "riscv64",
    target_arch = "loongarch64",
    all(target_arch = "powerpc64", target_endian = "little"),
))]
mod filter {
    use std::mem::offset_of;

    use libc::{
        AF_INET, AF_INET6, AF_NETLINK, AF_UNIX, BPF_ABS, BPF_ALU, BPF_AND, BPF_JEQ, BPF_JMP, BPF_JSET, BPF_K, BPF_LD,
        BPF_RET, BPF_W, EAFNOSUPPORT, EMFILE, ENOSYS, EPERM, SOCK_SEQPACKET, SOCK_STREAM, seccomp_data, sock_filter,
    };

    use super::*;

    #[cfg(target_arch = "x86_64")]
    const ARCHITECTURE: u32 = 0xC000_003E;
    #[cfg(target_arch = "aarch64")]
    const ARCHITECTURE: u32 = 0xC000_00B7;
    // These three were never built, as no machine here has one of them.
    #[cfg(target_arch = "riscv64")]
    const ARCHITECTURE: u32 = 0xC000_00F3;
    #[cfg(target_arch = "loongarch64")]
    const ARCHITECTURE: u32 = 0xC000_0102;
    #[cfg(target_arch = "powerpc64")]
    const ARCHITECTURE: u32 = 0xC000_0015;

    #[cfg(not(target_arch = "riscv64"))]
    const KEXEC_FILE_LOAD: libc::c_long = libc::SYS_kexec_file_load;
    /// Missing in the libc crate.
    #[cfg(target_arch = "riscv64")]
    const KEXEC_FILE_LOAD: libc::c_long = 294;

    /// The flags of `clone` that make one. The one for time, 0x80, is part of the exit signal there, which ignores it.
    const NAMESPACES: u32 = 0x7E02_0000;
    const TIOCSTI: u32 = 0x5412;
    const TIOCLINUX: u32 = 0x541C;

    /// Other processes, the kernel's wider interfaces and anything that changes namespaces. Most need privileges the
    /// worker does not have, and the filter does not rely on that.
    const DENIED: [libc::c_long; 48] = [
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_kcmp,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_pivot_root,
        libc::SYS_chroot,
        libc::SYS_setns,
        libc::SYS_unshare,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_userfaultfd,
        // Counted for all of the user's programs together.
        libc::SYS_fanotify_init,
        // And these for the whole system.
        libc::SYS_io_setup,
        libc::SYS_kexec_load,
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_reboot,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        libc::SYS_acct,
        libc::SYS_quotactl,
        libc::SYS_syslog,
        libc::SYS_settimeofday,
        libc::SYS_clock_settime,
        libc::SYS_clock_adjtime,
        libc::SYS_adjtimex,
        libc::SYS_open_by_handle_at,
        libc::SYS_name_to_handle_at,
        KEXEC_FILE_LOAD,
        libc::SYS_pidfd_getfd,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        libc::SYS_open_tree,
        libc::SYS_move_mount,
        libc::SYS_fsopen,
        libc::SYS_fsconfig,
        libc::SYS_fsmount,
        libc::SYS_fspick,
        libc::SYS_mount_setattr,
        // quotactl_fd and open_tree_attr.
        443,
        467,
    ];

    #[derive(Default)]
    struct Filter(Vec<sock_filter>);

    impl Filter {
        fn jump(&mut self, code: u32, k: u32, jt: u8, jf: u8) {
            self.0.push(sock_filter { code: code as u16, jt, jf, k });
        }

        fn statement(&mut self, code: u32, k: u32) {
            self.jump(code, k, 0, 0);
        }

        fn equals(&mut self, k: u32, jt: u8, jf: u8) {
            self.jump(BPF_JMP | BPF_JEQ | BPF_K, k, jt, jf);
        }

        fn load(&mut self, offset: usize) {
            self.statement(BPF_LD | BPF_W | BPF_ABS, offset as u32);
        }

        /// The low word of an argument.
        fn load_argument(&mut self, index: usize) {
            let low = if cfg!(target_endian = "big") { 4 } else { 0 };
            self.load(offset_of!(seccomp_data, args) + index * 8 + low);
        }

        fn give(&mut self, action: u32) {
            self.statement(BPF_RET | BPF_K, action);
        }

        fn deny(&mut self, error: c_int) {
            self.give(libc::SECCOMP_RET_ERRNO | (error as u32 & libc::SECCOMP_RET_DATA));
        }

        /// Runs `body` only for that syscall. Each rule loads the number first, so a rule may clobber the accumulator.
        fn rule(&mut self, number: libc::c_long, body: impl FnOnce(&mut Self)) {
            let mut inner = Self::default();
            body(&mut inner);
            self.load(offset_of!(seccomp_data, nr));
            let length = u8::try_from(inner.0.len()).expect("a rule is short");
            self.equals(number as u32, 0, length);
            self.0.append(&mut inner.0);
        }
    }

    fn filter(confinement: &Confinement) -> Vec<sock_filter> {
        let mut all = Filter::default();
        // A syscall made through another ABI would be matched against the wrong numbers.
        all.load(offset_of!(seccomp_data, arch));
        all.equals(ARCHITECTURE, 1, 0);
        all.give(libc::SECCOMP_RET_KILL_PROCESS);
        // The x32 ABI shares the architecture value and has its own numbers.
        #[cfg(target_arch = "x86_64")]
        {
            all.load(offset_of!(seccomp_data, nr));
            all.jump(BPF_JMP | libc::BPF_JGE | BPF_K, 0x4000_0000, 0, 1);
            all.deny(ENOSYS);
        }
        for number in DENIED {
            all.rule(number, |rule| rule.deny(EPERM));
        }
        if !confinement.may_watch {
            // As if there were none left, which whoever asks is ready for.
            all.rule(libc::SYS_inotify_init1, |rule| rule.deny(EMFILE));
            #[cfg(any(target_arch = "x86_64", target_arch = "powerpc64"))]
            all.rule(libc::SYS_inotify_init, |rule| rule.deny(EMFILE));
        }
        // All calls for sockets in one, with what they are about behind a pointer. libc has the others.
        #[cfg(target_arch = "powerpc64")]
        all.rule(libc::SYS_socketcall, |rule| rule.deny(ENOSYS));
        // Its flags are behind a pointer the filter cannot read. libc falls back to clone.
        all.rule(libc::SYS_clone3, |rule| rule.deny(ENOSYS));
        // clone may make threads and processes, not namespaces.
        all.rule(libc::SYS_clone, |rule| {
            rule.load_argument(0);
            rule.jump(BPF_JMP | BPF_JSET | BPF_K, NAMESPACES, 0, 1);
            rule.deny(EPERM);
        });
        // Typing into the controlling terminal, and the console's own ioctls.
        all.rule(libc::SYS_ioctl, |rule| {
            rule.load_argument(1);
            rule.equals(TIOCSTI, 1, 0);
            rule.equals(TIOCLINUX, 0, 1);
            rule.deny(EPERM);
        });
        // The shell closes what the worker sends it, and the last close of a socket that lingers waits for its peer. It can't
        // be made to, which whoever asks doesn't need to know.
        all.rule(libc::SYS_setsockopt, |rule| {
            rule.load_argument(1);
            rule.equals(libc::SOL_SOCKET as u32, 0, 3);
            rule.load_argument(2);
            rule.equals(libc::SO_LINGER as u32, 0, 1);
            rule.deny(0);
        });
        // Only the default execution domain, or asking which one is set.
        all.rule(libc::SYS_personality, |rule| {
            rule.load_argument(0);
            rule.equals(0, 2, 0);
            rule.equals(0xffff_ffff, 1, 0);
            rule.deny(EPERM);
        });
        // New sockets: none without the network grant, internet sockets with it. The worker's connections to the shell were
        // made for it, and socketpair stays available for a pair of connected AF_UNIX sockets, which reach each other and
        // nothing else. A datagram socket can send to any other by its name, even one of a pair. socket never makes one of
        // either, so nothing can be reached by path or by abstract name.
        all.rule(libc::SYS_socketpair, |rule| {
            rule.load_argument(0);
            rule.equals(AF_UNIX as u32, 0, 4);
            rule.load_argument(1);
            rule.statement(BPF_ALU | BPF_AND | BPF_K, 0xf);
            rule.equals(SOCK_STREAM as u32, 2, 0);
            rule.equals(SOCK_SEQPACKET as u32, 1, 0);
            rule.deny(EAFNOSUPPORT);
        });
        all.rule(libc::SYS_socket, |rule| {
            if confinement.network {
                rule.load_argument(0);
                rule.equals(AF_INET as u32, 5, 0);
                rule.equals(AF_INET6 as u32, 4, 0);
                rule.equals(AF_NETLINK as u32, 0, 2);
                // Routing lookups, which resolving a name needs.
                rule.load_argument(2);
                rule.equals(0, 1, 0);
                rule.deny(EAFNOSUPPORT);
                rule.give(libc::SECCOMP_RET_ALLOW);
            } else if confinement.proxy_port.is_some() {
                // The worker's network namespace has a loopback and nothing else. A TCP socket there reaches the relay to
                // the shell's proxy, which Landlock narrows to that one port.
                rule.load_argument(0);
                rule.equals(AF_INET as u32, 0, 3);
                rule.load_argument(1);
                rule.statement(BPF_ALU | BPF_AND | BPF_K, 0xf);
                rule.equals(SOCK_STREAM as u32, 4, 3);
                rule.equals(AF_NETLINK as u32, 0, 2);
                rule.load_argument(2);
                rule.equals(0, 1, 0);
                rule.deny(EAFNOSUPPORT);
                rule.give(libc::SECCOMP_RET_ALLOW);
            } else {
                rule.deny(EAFNOSUPPORT);
            }
        });
        all.give(libc::SECCOMP_RET_ALLOW);
        all.0
    }

    pub fn apply(confinement: &Confinement) -> Result<(), String> {
        let mut filter = filter(confinement);
        let len = u16::try_from(filter.len()).map_err(|_| "seccomp: the filter is too long")?;
        let program = libc::sock_fprog { len, filter: filter.as_mut_ptr() };
        let (mode, flags) = (libc::SECCOMP_SET_MODE_FILTER, libc::SECCOMP_FILTER_FLAG_TSYNC);
        // SAFETY: the program points at as many instructions as it says, for as long as the call.
        match unsafe { libc::syscall(libc::SYS_seccomp, mode, flags, &raw const program) } {
            0 => Ok(()),
            -1 => Err(format!("seccomp: {}", io::Error::last_os_error())),
            // Then none of them has it.
            thread => Err(format!("seccomp: thread {thread} could not take the filter")),
        }
    }
}
