//! Preloaded into the shell: the date stands still, so that two runs show the same clocks, and all else goes on. With
//! libfaketime the waits of the software renderer end at once, and with them what draws into pictures.
//! A date to come, as a wait until a time by this clock would otherwise be over.
use std::ffi::{c_int, c_long, c_void};

/// 2031-12-17 10:30:00 UTC, a Wednesday.
const NOW: c_long = 1_955_269_800;
const REALTIME: [c_int; 2] = [0, 5];
#[cfg(target_arch = "aarch64")]
const CLOCK_GETTIME: c_long = 113;
#[cfg(target_arch = "x86_64")]
const CLOCK_GETTIME: c_long = 228;

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
}

// SAFETY: these replace the functions of the C library, whose callers give a pointer to two numbers, or null for `time`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clock_gettime(clock: c_int, to: *mut [c_long; 2]) -> c_int {
    if REALTIME.contains(&clock) {
        unsafe { *to = [NOW, 0] };
        return 0;
    }
    unsafe { syscall(CLOCK_GETTIME, clock, to) as c_int }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gettimeofday(to: *mut [c_long; 2], _: *mut c_void) -> c_int {
    unsafe { *to = [NOW, 0] };
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn time(to: *mut c_long) -> c_long {
    if !to.is_null() {
        unsafe { *to = NOW };
    }
    NOW
}
