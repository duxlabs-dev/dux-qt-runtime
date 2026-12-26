//! The backend behind a C entry, as `dqr_main` will be: a program that is not Rust loads it and calls it on its main
//! thread. `library desktop` runs the desktop demo; without arguments windows open and close by themselves.
#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_int};

#[cfg(target_os = "macos")]
#[path = "../tests/common/callbacks.rs"]
mod callbacks;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "desktop.rs"]
mod desktop;
#[cfg(target_os = "macos")]
#[path = "../tests/common/spec.rs"]
mod spec;

/// # Safety
/// `argv` holds `argc` C strings.
// SAFETY: nothing else in the process has this name.
#[unsafe(no_mangle)]
#[expect(clippy::multiple_unsafe_ops_per_block, reason = "the string and its place in the array are one promise")]
pub unsafe extern "C" fn dux_test_main(argc: c_int, argv: *const *const c_char) -> c_int {
    let args: Vec<String> = (0..argc.max(0) as usize)
        // SAFETY: the caller gives `argc` strings.
        .map(|i| unsafe { CStr::from_ptr(*argv.add(i)) }.to_string_lossy().into_owned())
        .collect();
    run(&args)
}

#[cfg(target_os = "macos")]
fn run(args: &[String]) -> c_int {
    if args.get(1).is_some_and(|a| a == "desktop") { desktop::run() } else { callbacks::run() }
}

#[cfg(not(target_os = "macos"))]
fn run(_: &[String]) -> c_int {
    eprintln!("this example runs on macOS only");
    1
}
