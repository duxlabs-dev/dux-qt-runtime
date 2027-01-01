//! What the standard library has no safe way for when a program is started or told something.
#![allow(unsafe_code)]

use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::Command;

use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal, setsid};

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

/// Starts the program as no child of ours and in a session of its own, so it is for the system to take note of its end.
/// What the command starts is over at once, and is to be waited for. `tell`, a socket, gets a pidfd of the program.
pub fn detach(command: &mut Command, tell: Option<OwnedFd>) {
    let detach = move || {
        setsid()?;
        let Some(program) = fork()? else { return Ok(()) };
        // It is a child of this process, which doesn't wait for it, so the number is still its own.
        if let Some(tell) = &tell
            && let Ok(program) = pidfd_open(program, PidfdFlags::empty())
        {
            let files = [program.as_fd()];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut with = SendAncillaryBuffer::new(&mut space);
            with.push(SendAncillaryMessage::ScmRights(&files));
            let _ = sendmsg(tell, &[IoSlice::new(&[0])], &mut with, SendFlags::DONTWAIT | SendFlags::NOSIGNAL);
        }
        // SAFETY: ends this process without running anything of the shell's.
        unsafe { libc::_exit(0) }
    };
    // SAFETY: between fork and exec it makes system calls and nothing else. It allocates nothing and takes no lock.
    unsafe { command.pre_exec(detach) };
}

/// The child's number, or nothing in the child. By the system's own call: the C library's takes locks, which another
/// thread of the shell can have held when this process was made.
fn fork() -> io::Result<Option<Pid>> {
    // SAFETY: with no flags but the signal at its end, the child has its own copy of everything and goes on from here.
    let child = unsafe {
        libc::syscall(libc::SYS_clone, libc::c_long::from(libc::SIGCHLD), 0_usize, 0_usize, 0_usize, 0_usize)
    };
    if child < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(i32::try_from(child).ok().and_then(Pid::from_raw))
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
