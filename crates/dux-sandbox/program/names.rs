//! What a worker, its shell and the programs the small one stands in for agree on. Used by both the library and
//! `main.rs`, which has nothing but the standard library.

/// The program's path in the sandbox, and so the name of a worker's process.
pub const WORKER_PROGRAM: &str = "/dux-qt-worker";
/// First on the sandbox's PATH: the programs the shell runs for the worker, by name, each a link to the worker's own.
pub const HOST_PROGRAMS_DIR: &str = "/dux-programs";
/// In it, a directory for each program the shell runs only with some first arguments, which holds one directory for each
/// of those.
pub const HOST_PROGRAMS_ONLY: &str = "/dux-programs/.only";
/// A script that starts the worker's program under this name is in the place of each host program in the system's
/// directories, as one a script calls by its path. What was there is below the other, at the same path.
pub const HOST_PROGRAMS_RUN: &str = "/dux-programs/.run";
pub const HOST_PROGRAMS_OWN: &str = "/dux-programs/.own";
