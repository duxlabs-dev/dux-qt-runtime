//! Locks that tell whether the process that wrote a file still runs.
//!
//! Ported from src/core/filelock.cpp of dux-qt-runtime (LGPL-3.0-only).
//!
//! They cover the whole file for writing and last until it closes. On Unix that is any descriptor of the
//! file in the process, so a process must not open and close a file it holds a lock on.

use std::fs::File;
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockResult {
    Acquired,
    Contended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockHolder {
    /// Unknown where the system can't name the holder, which is always on Windows.
    pub pid: Option<i32>,
}

#[cfg(unix)]
mod imp {
    use super::*;
    use rustix::fs::{FlockOperation, fcntl_lock};
    use rustix::io::Errno;
    use rustix::process::{Flock, FlockType, fcntl_getlk};

    pub fn try_lock(file: &File) -> io::Result<LockResult> {
        match fcntl_lock(file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(LockResult::Acquired),
            Err(Errno::ACCESS | Errno::AGAIN) => Ok(LockResult::Contended),
            Err(error) => Err(error.into()),
        }
    }

    pub fn holder(file: &File) -> Option<LockHolder> {
        let lock = fcntl_getlk(file, &Flock::from(FlockType::WriteLock)).ok()??;
        Some(LockHolder { pid: lock.pid.map(|pid| pid.as_raw_nonzero().get()) })
    }

    pub fn wait_unlocked(file: &File) -> io::Result<()> {
        // A read lock, so other waiters aren't blocked once this one has it.
        loop {
            match fcntl_lock(file, FlockOperation::LockShared) {
                Err(Errno::INTR) => {}
                result => return Ok(result?),
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::windows::{LockKind, lock_file, unlock_file};
    use windows_sys::Win32::Foundation::ERROR_LOCK_VIOLATION;

    fn contended(error: &io::Error) -> bool {
        error.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32)
    }

    pub fn try_lock(file: &File) -> io::Result<LockResult> {
        match lock_file(file, LockKind::Exclusive, false) {
            Ok(()) => Ok(LockResult::Acquired),
            Err(e) if contended(&e) => Ok(LockResult::Contended),
            Err(e) => Err(e),
        }
    }

    // There is no query for locks, so this takes a shared one and gives it back.
    pub fn holder(file: &File) -> Option<LockHolder> {
        match lock_file(file, LockKind::Shared, false) {
            Err(e) => contended(&e).then_some(LockHolder { pid: None }),
            Ok(()) => {
                unlock_file(file);
                None
            }
        }
    }

    pub fn wait_unlocked(file: &File) -> io::Result<()> {
        lock_file(file, LockKind::Shared, true)
    }
}

/// Locks the file for writing, without waiting.
pub fn try_lock(file: &File) -> io::Result<LockResult> {
    imp::try_lock(file)
}

/// Who else has the file locked. A process does not see its own locks on Unix.
pub fn holder(file: &File) -> Option<LockHolder> {
    imp::holder(file)
}

/// Blocks until no other process has the file locked.
pub fn wait_unlocked(file: &File) -> io::Result<()> {
    imp::wait_unlocked(file)
}
