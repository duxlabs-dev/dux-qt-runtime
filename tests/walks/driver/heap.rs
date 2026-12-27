// SPDX-License-Identifier: LGPL-3.0-only
//! Test process only. glibc's arena totals and the change in Qt object count
//! since library initialization are only available through their native ABI.
#![allow(unsafe_code)]
use std::{
    ffi::c_void,
    io::Write,
    os::unix::net::UnixListener,
    sync::atomic::{AtomicIsize, Ordering},
};
#[repr(C)]
struct Info([usize; 10]);
unsafe extern "C" {
    fn mallinfo2() -> Info;
    fn dlsym(handle: *mut c_void, name: *const std::ffi::c_char) -> *mut c_void;
}
static LIVE: AtomicIsize = AtomicIsize::new(0);
extern "C" fn add(_: *mut c_void) {
    LIVE.fetch_add(1, Ordering::Relaxed);
}
extern "C" fn remove(_: *mut c_void) {
    LIVE.fetch_sub(1, Ordering::Relaxed);
}
fn hook() -> bool {
    // SAFETY: null selects the process namespace, the name is terminated.
    let p = unsafe { dlsym(std::ptr::null_mut(), c"qtHookData".as_ptr()) }.cast::<usize>();
    if p.is_null() {
        return false;
    }
    // SAFETY: Qt 6 exports the word array with size in slot one. Only
    // install in empty slots at process startup, before the GUI thread runs.
    unsafe {
        if *p.add(1) < 5 || *p.add(2) >> 16 != 6 || *p.add(3) != 0 || *p.add(4) != 0 {
            return false;
        }
        *p.add(3) = add as *const () as usize;
        *p.add(4) = remove as *const () as usize;
    }
    true
}
#[used]
#[unsafe(link_section = ".init_array")]
static START: extern "C" fn() = start;
extern "C" fn start() {
    if let Some(path) = std::env::var_os("LONG_ALLOC") {
        if !matches!(
            std::env::args_os()
                .next()
                .as_deref()
                .and_then(|n| std::path::Path::new(n).file_name())
                .and_then(|s| s.to_str()),
            Some("ours" | "qt")
        ) {
            return;
        }
        let Ok(socket) = UnixListener::bind(path) else {
            return;
        };
        let qt = hook();
        std::thread::spawn(move || {
            for peer in socket.incoming().flatten() {
                // SAFETY: glibc returns ten size_t fields by value under its arena locks.
                let i = unsafe { mallinfo2() }.0;
                let _ = writeln!(
                    &peer,
                    "{} {} {}",
                    i[7] + i[4],
                    i[0] + i[4],
                    if qt { LIVE.load(Ordering::Relaxed).to_string() } else { String::new() }
                );
            }
        });
    }
}
