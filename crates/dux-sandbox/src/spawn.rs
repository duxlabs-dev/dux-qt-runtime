//! What the standard library has no safe way for when a program is started or told something.
#![allow(unsafe_code)]

use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::Command;

use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{Signal, pidfd_send_signal};

/// Gives the program these files under the numbers they have here, and no other program that starts meanwhile. They are
/// closed here with the command.
pub fn hand_over(command: &mut Command, files: Vec<OwnedFd>) {
    let hand_over = move || {
        for file in &files {
            fcntl_setfd(file, FdFlags::empty())?;
        }
        Ok(())
    };
    // SAFETY: between fork and exec it makes system calls and nothing else. It allocates nothing and takes no lock.
    unsafe { command.pre_exec(hand_over) };
}

/// Any signal a program can be sent, by its number. Nothing happens for another number or once the process is over.
pub fn signal(process: impl AsFd, number: i32) {
    // Those between are the C library's own.
    if !(1..=31).contains(&number) && !(libc::SIGRTMIN()..=libc::SIGRTMAX()).contains(&number) {
        return;
    }
    // SAFETY: a signal that exists and isn't the C library's.
    let signal = unsafe { Signal::from_raw_unchecked(number) };
    let _ = pidfd_send_signal(process, signal);
}
