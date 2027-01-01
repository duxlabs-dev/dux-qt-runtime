//! What the standard library has no safe way for when a program is started or told something.
#![allow(unsafe_code)]

use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, IntoRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use rustix::io::{Errno, FdFlags, fcntl_dupfd_cloexec, fcntl_setfd};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use rustix::process::{
    Pid, PidfdFlags, Resource, Signal, getpid, getppid, getrlimit, pidfd_open, pidfd_send_signal,
    set_parent_process_death_signal, setsid,
};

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

/// Has the system ask the program to end when the thread that starts it is gone, however the shell ends. It can still save
/// what it has, as one that records the screen does. One that ignores it stays: nobody is left to wait for it.
pub fn end_with_us(command: &mut Command) {
    let us = getpid();
    let follow = move || {
        set_parent_process_death_signal(Some(Signal::TERM))?;
        // The shell can have been gone by then.
        if getppid() == Some(us) { Ok(()) } else { Err(Errno::SRCH.into()) }
    };
    // SAFETY: between fork and exec it makes system calls and nothing else. It allocates nothing and takes no lock.
    unsafe { command.pre_exec(follow) };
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

/// Where the worker finds its two connections to the shell.
pub const CONTROL: RawFd = 3;
pub const WAYLAND: RawFd = 4;
/// Where bubblewrap reads the program the worker starts as.
pub const PROGRAM: RawFd = 5;
/// The socket it hands its outgoing connections to the shell on, if it has one.
pub const PROXY: RawFd = 6;

/// The most files that can be given, one for each of the numbers above.
const FILES: usize = 4;

/// Starts bubblewrap with these files as [`CONTROL`], [`WAYLAND`], [`PROGRAM`] and [`PROXY`], in this order, and no other
/// but the first three. They are closed here.
pub fn worker(mut command: Command, files: Vec<OwnedFd>) -> io::Result<Child> {
    let count = files.len().min(FILES);
    let place = move || {
        // Each could be where another belongs, so all are moved out of the way first.
        let mut moved = [-1; FILES];
        for (file, moved) in files.iter().zip(&mut moved) {
            *moved = fcntl_dupfd_cloexec(file, 16)?.into_raw_fd();
        }
        for (number, moved) in (CONTROL..).zip(&moved[..count]) {
            // SAFETY: only changes what two numbers stand for in this process, which is about to become another program.
            if unsafe { libc::dup2(*moved, number) } == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        close_from(CONTROL + count as RawFd)
    };
    // SAFETY: between fork and exec it makes system calls and nothing else. It allocates nothing and takes no lock.
    unsafe { command.pre_exec(place) };

    // The standard library tells of a failed start over a pipe of its own. With these numbers taken for as long as that
    // takes, it isn't where one of the files goes.
    let mut taken = Vec::new();
    loop {
        let file = std::fs::File::open("/dev/null")?;
        if file.as_raw_fd() >= CONTROL + FILES as RawFd {
            break;
        }
        taken.push(file);
    }
    command.spawn()
}

/// Has all files from this number on closed when the program starts. Not before: one tells whether it did.
fn close_from(first: RawFd) -> io::Result<()> {
    // SAFETY: marks files of this process, which is about to become another program.
    if unsafe { libc::syscall(libc::SYS_close_range, first, libc::c_int::MAX, libc::CLOSE_RANGE_CLOEXEC) } == 0 {
        return Ok(());
    }
    // Before Linux 5.11.
    let most = getrlimit(Resource::Nofile).current.unwrap_or(1 << 20).min(1 << 20) as RawFd;
    for number in first..most {
        // SAFETY: as above, and a number that isn't open is an error that changes nothing.
        unsafe { libc::fcntl(number, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok(())
}
