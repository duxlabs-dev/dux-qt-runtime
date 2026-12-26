//! What runs in the process that crashed.
//!
//! Any lock may be held there and any memory broken, so from [`handle`] on nothing allocates, locks or panics: only
//! system calls, on what [`install`] prepared.
//!
//! Ported from src/crash/handler.cpp of dux-qt-runtime (LGPL-3.0-only). The C++ handler unwinds the stack itself. This
//! one saves the stack, and the reporter unwinds it.
#![allow(unsafe_code)]

use std::ffi::{CString, OsString, c_char, c_int, c_void};
use std::fs::File;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI32, AtomicPtr, Ordering};
use std::time::Duration;

use nix::sys::signal::{SaFlags, SigAction, SigHandler, SigSet, Signal, kill, sigaction};
use nix::unistd::{getpid, gettid};
use rustix::io::{FdFlags, fcntl_setfd};

use super::snapshot::{Registers, Snapshot};

const SIGNALS: [Signal; 6] =
    [Signal::SIGSEGV, Signal::SIGABRT, Signal::SIGFPE, Signal::SIGILL, Signal::SIGBUS, Signal::SIGTRAP];

/// Ends in null, as `execve` wants it. The strings are never freed.
type Strings = Vec<AtomicPtr<c_char>>;

struct State {
    file: File,
    /// Where the snapshot goes in the file.
    at: u64,
    executable: CString,
    arguments: Strings,
    environment: Strings,
}

/// A signal handler is given nothing of its owner's, so this has to be global.
static STATE: OnceLock<State> = OnceLock::new();
/// The thread that crashed first.
static CRASHED: AtomicI32 = AtomicI32::new(0);

fn strings(strings: impl Iterator<Item = OsString>) -> Strings {
    let strings = strings.filter_map(|s| CString::new(s.into_vec()).ok()).map(CString::into_raw);
    strings.chain([std::ptr::null_mut()]).map(AtomicPtr::new).collect()
}

/// From here on a crash saves a snapshot to the file and starts the program again, twice: in the same process, and in
/// a new one to report the crash. Only the first call in a process counts.
pub(super) fn install(
    file: File,
    at: u64,
    executable: OsString,
    arguments: impl Iterator<Item = OsString>,
    environment: impl Iterator<Item = OsString>,
) -> io::Result<()> {
    let state = State {
        file,
        at,
        executable: CString::new(executable.into_vec())?,
        arguments: strings(arguments),
        environment: strings(environment),
    };
    STATE.set(state).map_err(|_| io::ErrorKind::AlreadyExists)?;
    // On the alternate stack, which Rust gives every thread: the usual one may be what ran out.
    let flags = SaFlags::SA_SIGINFO | SaFlags::SA_ONSTACK;
    let action = SigAction::new(SigHandler::SigAction(handle), flags, SigSet::empty());
    SIGNALS.into_iter().try_for_each(|signal| set_action(signal, &action))?;
    Ok(())
}

fn set_action(signal: Signal, action: &SigAction) -> nix::Result<()> {
    // SAFETY: the action is the default one or `handle`, which does only what a handler may.
    unsafe { sigaction(signal, action) }.map(drop)
}

extern "C" fn handle(signal: c_int, info: *mut libc::siginfo_t, context: *mut c_void) {
    let thread = gettid().as_raw();
    if let Err(first) = CRASHED.compare_exchange(0, thread, Ordering::Relaxed, Ordering::Relaxed) {
        if first == thread {
            // This handler crashed.
            _ = kill(getpid(), Signal::SIGKILL);
        }
        wait_for_the_end();
    }
    // The mask outlives execve.
    _ = SigSet::all().thread_unblock();
    let Some(state) = STATE.get() else { die(signal) };

    // SAFETY: the kernel passes a valid siginfo_t, which lives as long as the handler runs.
    let info = unsafe { &*info };
    // SAFETY: all of its variants are plain numbers, so any may be read.
    let address = unsafe { info.si_addr() } as u64;
    let address = (info.si_code > 0 && signal != libc::SIGABRT).then_some(address);
    // SAFETY: with SA_SIGINFO this is a ucontext_t, which lives as long as the handler runs.
    let context = unsafe { &*context.cast::<libc::ucontext_t>() };
    let mut snapshot = Snapshot { signal: signal as u64, address, registers: registers(context), ..Default::default() };
    snapshot.save_memory(&state.file, state.at);

    // The core dump is of a copy, since this process goes on.
    snapshot.core = match fork() {
        0 => die(signal),
        process => process.into(),
    };
    snapshot.save(&state.file, state.at);
    let reporter = fork();
    if reporter > 0 {
        snapshot.reporter = reporter.into();
        snapshot.save(&state.file, state.at);
    }

    _ = fcntl_setfd(&state.file, FdFlags::empty());
    execute(&state.executable, state);
    // The file is gone, but the kernel still has it.
    execute(c"/proc/self/exe", state);
    die(signal)
}

/// The id of the new process, 0 in it, or negative without one.
fn fork() -> i32 {
    // The function of the C library takes locks, which this thread may hold already.
    // SAFETY: without flags for sharing, the child has a copy of all memory and goes on on its copy of the stack.
    let process = unsafe { libc::syscall(libc::SYS_clone, libc::SIGCHLD, 0, 0, 0, 0) };
    process as i32
}

fn execute(program: &std::ffi::CStr, state: &State) {
    // SAFETY: both arrays end in null and hold strings that were leaked, and an AtomicPtr is laid out as a pointer.
    _ = unsafe { libc::execve(program.as_ptr(), state.arguments.as_ptr().cast(), state.environment.as_ptr().cast()) };
}

/// Ends the process as if there was no handler.
fn die(signal: c_int) -> ! {
    if let Ok(signal) = Signal::try_from(signal) {
        _ = set_action(signal, &SigAction::new(SigHandler::SigDfl, SaFlags::empty(), SigSet::empty()));
        _ = kill(getpid(), signal);
    }
    wait_for_the_end()
}

fn wait_for_the_end() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(target_arch = "aarch64")]
fn registers(context: &libc::ucontext_t) -> Registers {
    let machine = &context.uc_mcontext;
    Registers { pc: machine.pc, sp: machine.sp, fp: machine.regs[29], lr: machine.regs[30] }
}

#[cfg(target_arch = "x86_64")]
fn registers(context: &libc::ucontext_t) -> Registers {
    let register = |index: c_int| context.uc_mcontext.gregs[index as usize] as u64;
    Registers { pc: register(libc::REG_RIP), sp: register(libc::REG_RSP), fp: register(libc::REG_RBP), lr: 0 }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
fn registers(_context: &libc::ucontext_t) -> Registers {
    Registers::default()
}
