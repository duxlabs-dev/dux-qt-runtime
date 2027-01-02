//! What a plugin with a program of its own may ask of the kernel.
#![allow(unsafe_code)]

/// Prints those of these that the kernel does, one a line.
pub fn probe() -> i32 {
    let mut pair = [0i32; 2];
    let pair = pair.as_mut_ptr().addr();
    let [unix, inet, stream, datagram] =
        [libc::AF_UNIX, libc::AF_INET, libc::SOCK_STREAM, libc::SOCK_DGRAM].map(|number| number as usize);
    let mut context = 0usize;
    let context = (&raw mut context).addr();
    let users = libc::CLONE_NEWUSER as usize;
    let buffer = vec![0u8; 1 << 20];
    let calls = [
        ("namespace by clone", libc::SYS_clone, [users | libc::SIGCHLD as usize, 0, 0, 0]),
        ("namespace", libc::SYS_unshare, [users, 0, 0, 0]),
        ("clone3", libc::SYS_clone3, [0; 4]),
        ("io_uring", libc::SYS_io_uring_setup, [1, 0, 0, 0]),
        // For files by their number, which needs no privileges.
        ("fanotify", libc::SYS_fanotify_init, [0x200, 0, 0, 0]),
        ("aio", libc::SYS_io_setup, [1, context, 0, 0]),
        ("much locked memory", libc::SYS_mlock, [buffer.as_ptr().addr(), buffer.len(), 0, 0]),
        ("ptrace", libc::SYS_ptrace, [libc::PTRACE_TRACEME as usize, 0, 0, 0]),
        ("typing into the terminal", libc::SYS_ioctl, [0, libc::TIOCSTI as usize, c"x".as_ptr().addr(), 0]),
        ("socket with a path", libc::SYS_socket, [unix, stream, 0, 0]),
        ("pair that can send anywhere", libc::SYS_socketpair, [unix, datagram, 0, pair]),
        ("pair", libc::SYS_socketpair, [unix, stream, 0, pair]),
        ("udp", libc::SYS_socket, [inet, datagram, 0, 0]),
        ("tcp", libc::SYS_socket, [inet, stream, 0, 0]),
    ];
    for (name, number, [a, b, c, d]) in calls {
        // SAFETY: each is refused, or changes nothing but this process and the array above, which stays until the end.
        // One made by clone goes on here as a copy of this process, which is fine as well.
        if unsafe { libc::syscall(number, a, b, c, d, 0) } != -1 {
            println!("{name}");
        }
    }
    // SAFETY: each only opens a file, which stays open until the end.
    if (0..9).all(|_| unsafe { libc::inotify_init1(0) } != -1) {
        println!("any number of watchers");
    }
    0
}
