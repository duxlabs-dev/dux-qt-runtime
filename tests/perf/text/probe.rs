//! Counts a program's allocations into the file PROBE_COUNTERS names, for `run.py`, which builds and preloads it
//! (glibc only). Three numbers: the allocations of the main thread, their bytes, and the bytes all threads hold.
use std::cell::Cell;
use std::ffi::{c_int, c_void};
use std::fs::OpenOptions;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::Relaxed};

// SAFETY: glibc's own, declared as its headers have them.
unsafe extern "C" {
    fn __libc_malloc(n: usize) -> *mut c_void;
    fn __libc_calloc(a: usize, b: usize) -> *mut c_void;
    fn __libc_realloc(p: *mut c_void, n: usize) -> *mut c_void;
    fn __libc_free(p: *mut c_void);
    fn __libc_memalign(a: usize, n: usize) -> *mut c_void;
    fn malloc_usable_size(p: *mut c_void) -> usize;
    fn mmap(at: *mut c_void, n: usize, prot: c_int, flags: c_int, fd: c_int, from: i64) -> *mut c_void;
    safe fn gettid() -> c_int;
    safe fn getpid() -> c_int;
}

static COUNTERS: AtomicPtr<[AtomicU64; 3]> = AtomicPtr::new(std::ptr::null_mut());

thread_local! {
    static MAIN: Cell<Option<bool>> = const { Cell::new(None) };
}

fn count(add: [u64; 3]) {
    // SAFETY: null, or the mapping `start` made, which stays.
    let Some(all) = (unsafe { COUNTERS.load(Relaxed).as_ref() }) else { return };
    for (c, n) in all.iter().zip(add) {
        c.fetch_add(n, Relaxed);
    }
}

fn size(p: *mut c_void) -> u64 {
    // SAFETY: a block of glibc's or null, which it takes too.
    unsafe { malloc_usable_size(p) as u64 }
}

fn took(p: *mut c_void, n: usize) -> *mut c_void {
    let is_main = MAIN.get().unwrap_or_else(|| {
        let is = gettid() == getpid();
        MAIN.set(Some(is));
        is
    });
    if !p.is_null() {
        count([is_main.into(), if is_main { n as u64 } else { 0 }, size(p)]);
    }
    p
}

fn gave(p: *mut c_void) {
    count([0, 0, size(p).wrapping_neg()]);
}

// SAFETY, for all of these: they pass on what they get to the functions whose places they take.
#[unsafe(no_mangle)]
unsafe extern "C" fn malloc(n: usize) -> *mut c_void {
    took(unsafe { __libc_malloc(n) }, n)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn calloc(a: usize, b: usize) -> *mut c_void {
    took(unsafe { __libc_calloc(a, b) }, a.wrapping_mul(b))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn realloc(p: *mut c_void, n: usize) -> *mut c_void {
    gave(p);
    took(unsafe { __libc_realloc(p, n) }, n)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn free(p: *mut c_void) {
    gave(p);
    unsafe { __libc_free(p) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memalign(a: usize, n: usize) -> *mut c_void {
    took(unsafe { __libc_memalign(a, n) }, n)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn aligned_alloc(a: usize, n: usize) -> *mut c_void {
    took(unsafe { __libc_memalign(a, n) }, n)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn posix_memalign(out: *mut *mut c_void, a: usize, n: usize) -> c_int {
    let p = took(unsafe { __libc_memalign(a, n) }, n);
    if p.is_null() {
        return 12;
    }
    unsafe { *out = p };
    0
}

extern "C" fn start() {
    let Some(path) = std::env::var_os("PROBE_COUNTERS") else { return };
    let Ok(f) = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path) else { return };
    if f.set_len(4096).is_ok() {
        // SAFETY: a new shared mapping (read, write) of a page the file has.
        let p = unsafe { mmap(std::ptr::null_mut(), 4096, 3, 1, f.as_raw_fd(), 0) };
        if p.addr() != usize::MAX {
            COUNTERS.store(p.cast(), Relaxed);
        }
    }
}

#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = start;
