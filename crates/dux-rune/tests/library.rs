//! Loads the backend as a library and lets it own the main thread's run loop, as a Go program does with `dqr_main`.
//! It shows windows, so it runs only with `DUX_TEST_WINDOWS=1`.
#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int};
use std::path::PathBuf;

#[path = "common/listed.rs"]
mod listed;

type Main = unsafe extern "C" fn(c_int, *const *const c_char) -> c_int;

fn main() {
    if listed::listed("library") {
        return;
    }
    if !cfg!(target_os = "macos") || std::env::var_os("DUX_TEST_WINDOWS").is_none() {
        println!("skipped: it shows windows on macOS; run it with DUX_TEST_WINDOWS=1");
        return;
    }
    let path = library();
    // SAFETY: our own library, which does nothing when loaded.
    let library = unsafe { libloading::Library::new(&path) }.unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // SAFETY: `examples/library.rs` declares it so.
    let entry: Main = *unsafe { library.get(b"dux_test_main") }.expect("the entry");
    let call = move || {
        let name = CString::new("library").expect("no NUL");
        let argv = [name.as_ptr(), std::ptr::null()];
        // SAFETY: one string, alive during the call.
        unsafe { entry(1, argv.as_ptr()) }
    };

    let elsewhere = std::thread::spawn(call).join().expect("an answer, not a panic");
    assert_eq!(elsewhere, 1, "off the main thread it says so and returns");
    assert_eq!(call(), 0, "all windows opened and closed");
    println!("library on the main thread: ok");
}

/// Cargo builds the examples with the tests, into `examples` of the profile's directory.
fn library() -> PathBuf {
    let name = libloading::library_filename("library");
    let exe = std::env::current_exe().expect("a path");
    let mut found = exe.ancestors().map(|d| d.join("examples").join(&name));
    found.find(|p| p.exists()).expect("the library: cargo build -p dux-rune --example library")
}
