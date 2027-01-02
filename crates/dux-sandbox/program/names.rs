//! What a worker, its shell and the programs the small one stands in for agree on. Used by both the library and
//! `main.rs`, which has nothing but the standard library.

/// The program's path in the sandbox, and so the name of a worker's process.
pub const WORKER_PROGRAM: &str = "/dux-qt-worker";
/// Where the runtime is in the sandbox, unless it is one of the system's. Not where the host has it, which can be below
/// the worker's home: there the worker could have put something else in its place.
pub const RUNTIME_FILE: &str = "/dux-qt-runtime";
/// What the runtime is, before its path: a library to open, or a program to become.
pub const RUNTIME_LIBRARY: &str = "library";
pub const RUNTIME_PROGRAM: &str = "program";
/// First on the sandbox's PATH: the programs the shell runs for the worker, by name, each a link to the worker's own.
pub const HOST_PROGRAMS_DIR: &str = "/dux-programs";
/// In it, a directory for each program the shell runs only with some first arguments, which holds one directory for each
/// of those.
pub const HOST_PROGRAMS_ONLY: &str = "/dux-programs/.only";
/// A script that starts the worker's program under this name is in the place of each host program in the system's
/// directories, as one a script calls by its path. What was there is below the other, at the same path.
pub const HOST_PROGRAMS_RUN: &str = "/dux-programs/.run";
pub const HOST_PROGRAMS_OWN: &str = "/dux-programs/.own";

/// The worker's own runtime directory, and what the relay has in it. Not in `/run`, which the shell can show it.
pub const RUNTIME_DIR: &str = "/dux-runtime";
pub const RELAY_DIR: &str = "/dux-runtime/programs";
/// In the one above.
pub const RELAY_PIPE: &str = "calls";
/// Each call has a directory with this prefix and six more letters.
pub const RELAY_CALL_PREFIX: &str = "call.";
pub const RELAY_CALL_LENGTH: usize = 11;
/// On the pipe, a line with a call's name is a new call. With two digits after it, it is a signal that the program got.
pub const RELAY_SIGNAL_LENGTH: usize = RELAY_CALL_LENGTH + 2;

/// Whose code started a process, for the program it may end up asking for: files, a line each.
pub const CALLERS_VARIABLE: &str = "DUX_SANDBOX_CALLERS";

// In a call's directory: `request` holds the callers, the working directory, the program's process id and the command
// line, each ending in a NUL. The pipe `in` leads to the worker and `out` back. Both carry frames of a type, a length of
// four bytes with the lowest first, and that many bytes. The program is gone when `in` has no writer left.
//
// The worker has opened both pipes and removed their names, and so they end with it.
pub const FRAME_TAKEN: u8 = b't';
pub const FRAME_INPUT: u8 = b'i';
pub const FRAME_INPUT_END: u8 = b'e';
/// The shell's program runs and takes input. Until then the program's own is left alone, as a script may have more to
/// read from it.
pub const FRAME_INPUT_WANTED: u8 = b'w';
/// It reads none any more, or never does. Whoever writes to the program that asked is to hear of that.
pub const FRAME_INPUT_CLOSED: u8 = b'c';
pub const FRAME_STDOUT: u8 = b'o';
pub const FRAME_STDERR: u8 = b'r';
/// One byte, the exit code.
pub const FRAME_EXIT: u8 = b'x';
pub const FRAME_HEAD: usize = 5;
pub const FRAME_MAX: usize = 65536;

pub fn frame_head(kind: u8, size: usize) -> [u8; FRAME_HEAD] {
    let size = (size as u32).to_le_bytes();
    [kind, size[0], size[1], size[2], size[3]]
}

pub fn frame_size(head: [u8; FRAME_HEAD]) -> usize {
    u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize
}
