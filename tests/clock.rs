use libc::{CLOCK_MONOTONIC, CLOCK_REALTIME, SYS_clock_gettime, c_int, clockid_t, timespec};

// SAFETY: this is the executable's sole definition of the Linux clock_gettime ABI.
#[unsafe(no_mangle)]
unsafe extern "C" fn clock_gettime(id: clockid_t, out: *mut timespec) -> c_int {
    let fixed = match id {
        CLOCK_MONOTONIC => super::monotonic_ns(),
        CLOCK_REALTIME => super::wall_ns(),
        _ => 0,
    };
    if fixed == 0 {
        // SAFETY: pass the caller's arguments to the kernel without calling this symbol again.
        return unsafe { libc::syscall(SYS_clock_gettime, id, out) as c_int };
    }
    let tv_sec = (fixed / 1_000_000_000) as _;
    let tv_nsec = (fixed % 1_000_000_000) as _;
    // SAFETY: clock_gettime requires a writable timespec from the caller.
    unsafe { out.write(timespec { tv_sec, tv_nsec }) };
    0
}
