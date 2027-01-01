//! The small program that a worker's process starts as. See `program/main.rs`.

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

#[path = "../program/names.rs"]
mod names;

pub use names::*;

/// The executable, to be shown to the sandbox as [`WORKER_PROGRAM`]. That is started under this path, with the
/// `kind` and the `path` of the [`runtime`] and the arguments of `dqr_main` after its name.
pub fn bytes() -> &'static [u8] {
    include_bytes!(concat!(env!("OUT_DIR"), "/dux-qt-worker"))
}

/// The file this code is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    /// [`RUNTIME_LIBRARY`], or [`RUNTIME_PROGRAM`] if the shell has it built in.
    pub kind: &'static str,
    pub path: PathBuf,
}

pub fn runtime() -> Option<Runtime> {
    let path = file_of(&std::fs::read("/proc/self/maps").ok()?, (runtime as *const ()).addr())?;
    let program = std::fs::read_link("/proc/self/exe").ok()?;
    let is_program = without_mark(program.as_os_str().as_bytes()) == path.as_os_str().as_bytes();
    Some(Runtime { kind: if is_program { RUNTIME_PROGRAM } else { RUNTIME_LIBRARY }, path })
}

fn file_of(maps: &[u8], address: usize) -> Option<PathBuf> {
    let line = maps.split(|byte| *byte == b'\n').find(|line| {
        let range = line.split(|byte| *byte == b' ').next().and_then(|range| str::from_utf8(range).ok());
        let ends = range.and_then(|range| range.split_once('-'));
        let Some((Ok(from), Ok(to))) = ends.map(|(from, to)| (number(from), number(to))) else { return false };
        (from..to).contains(&address)
    })?;
    let path = &line[line.iter().position(|byte| *byte == b'/')?..];
    Some(PathBuf::from(std::ffi::OsString::from_vec(without_mark(path).to_vec())))
}

/// One that was updated meanwhile has the new one in its place.
fn without_mark(path: &[u8]) -> &[u8] {
    path.strip_suffix(b" (deleted)").unwrap_or(path)
}

fn number(text: &str) -> Result<usize, std::num::ParseIntError> {
    usize::from_str_radix(text, 16)
}
