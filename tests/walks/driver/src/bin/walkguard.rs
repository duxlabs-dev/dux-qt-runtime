// SPDX-License-Identifier: LGPL-3.0-only
//! Restrict each walk process and its descendants before executing any fixture code.
//! Landlock ABI 3 includes cross-directory moves and truncation.
use std::{
    env,
    fs::File,
    io::{self, Read, Seek},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::Path,
    process::{self, Command, Stdio},
};

const EXECUTE: u64 = 1;
const WRITE: u64 = 2;
const READ: u64 = 4;
const LIST: u64 = 8;
const TREE: u64 = EXECUTE | READ | LIST;
const FS_V3: u64 = (1 << 15) - 1;
const PATH_BENEATH: u32 = 1;

#[repr(C, packed)]
struct PathRule {
    access: u64,
    fd: i32,
}

fn check(n: libc::c_long) -> io::Result<libc::c_long> {
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n) }
}

fn policy(abi: libc::c_long) -> io::Result<Vec<u64>> {
    if abi < 3 {
        return Err(io::Error::other("walk refused: Landlock ABI 3 required"));
    }
    let mut fields = vec![FS_V3];
    if abi >= 4 {
        fields.push(3); // handled_access_net: TCP bind and connect, no exceptions
    }
    if abi >= 6 {
        fields.push(3); // scoped: abstract UNIX sockets and signals
    }
    Ok(fields)
}

// Without a PID namespace the buses and daemon may outlive their parent.
// Keep them under a subreaper and stop only its own unreaped children.
fn supervise(command: &mut Command) -> io::Result<()> {
    // SAFETY: this prctl takes an integer and changes only the calling process.
    check(unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) }.into())?;
    let mut children = File::open("/proc/thread-self/children")?;
    let mut child = command.stdin(Stdio::null()).spawn()?;
    let mut pipe = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    let code = loop {
        if let Some(status) = child.try_wait()? {
            break status.code().unwrap_or(1);
        }
        // SAFETY: poll writes only the single live descriptor. The runner closes
        // its end at teardown, including when it exits unexpectedly.
        if unsafe { libc::poll(&mut pipe, 1, 250) } != 0 {
            child.kill()?;
            child.wait()?;
            break 0;
        }
    };
    loop {
        children.rewind()?;
        let mut ids = String::new();
        children.read_to_string(&mut ids)?;
        let Some(pid) = ids.split_whitespace().next() else { break };
        let pid = pid.parse::<i32>().expect("kernel child PID");
        assert!(pid > 0);
        // SAFETY: this single-threaded supervisor has not reaped this child, so
        // its PID cannot be reused. No status buffer is requested.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
            check(libc::waitpid(pid, std::ptr::null_mut(), 0).into())?;
        }
    }
    process::exit(code)
}

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    let run = args.next().expect("run directory");
    // SAFETY: the VERSION query takes a null attribute and zero size.
    let abi =
        check(unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<u64>(), 0usize, 1u32) })?;
    let fields = policy(abi)?;
    // SAFETY: fields contains exactly the u64 attributes supported at this ABI.
    let fd = check(unsafe {
        libc::syscall(libc::SYS_landlock_create_ruleset, fields.as_ptr(), size_of_val(fields.as_slice()), 0u32)
    })? as i32;
    let add = |path: &Path, access| -> io::Result<()> {
        let file = File::open(path)?;
        let access = if file.metadata()?.is_dir() { access } else { access & !LIST };
        let rule = PathRule { access, fd: file.as_raw_fd() };
        // SAFETY: the packed attribute and both file descriptors live through this call.
        check(unsafe { libc::syscall(libc::SYS_landlock_add_rule, fd, PATH_BENEATH, &rule, 0u32) })?;
        Ok(())
    };
    add(Path::new(&run), FS_V3)?;
    for path in [
        "/usr",
        "/etc/fonts",
        "/etc/ld.so.cache",
        "/etc/localtime",
        "/etc/machine-id",
        "/etc/nsswitch.conf",
        "/etc/passwd",
        "/etc/group",
        "/var/cache/fontconfig",
        "/lib",
        "/lib64",
        "/bin",
    ] {
        if Path::new(path).exists() {
            add(Path::new(path), TREE)?;
        }
    }
    for path in ["/dev/urandom", "/dev/random", "/dev/zero", "/proc/cpuinfo"] {
        add(Path::new(path), READ)?;
    }
    add(Path::new("/dev/null"), READ | WRITE)?;
    let mode = loop {
        let arg = args.next().expect("guard mode");
        if arg == "--" || arg == "--check" || arg == "--watch" {
            break arg;
        }
        add(Path::new(&arg), TREE)?;
    };
    if mode == "--watch" {
        add(Path::new("/proc/thread-self/children"), READ)?;
    }
    // SAFETY: these take integer arguments and restrict only this process and its descendants.
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }.into())?;
    check(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, fd, 0u32) })?;
    if mode == "--check" {
        let state = |min| if abi >= min { "restricted" } else { "unrestricted" };
        println!(
            "Landlock ABI {abi}, filesystem confined, TCP bind/connect {}, abstract sockets and signals {}, UDP and pathname sockets unrestricted by Landlock",
            state(4),
            state(6)
        );
        return Ok(());
    }
    let mut command = Command::new(args.next().expect("command"));
    command.args(args);
    if let Some(shm) = env::var_os("WALK_FIXTURE_LIB") {
        command.env("LD_PRELOAD", shm);
    }
    if mode == "--watch" {
        return supervise(&mut command);
    }
    Err(command.exec())
}

#[test]
fn kernel_fields() {
    assert!(policy(2).is_err());
    assert_eq!(policy(3).unwrap(), [FS_V3]);
    for abi in [4, 5] {
        assert_eq!(policy(abi).unwrap(), [FS_V3, 3]);
    }
    for abi in [6, 7] {
        assert_eq!(policy(abi).unwrap(), [FS_V3, 3, 3]);
    }
}
