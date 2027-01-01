//! What a worker's process starts as: the least that gets from an executable into the runtime, so that a worker carries
//! nothing of the program its shell lives in. It is built into the library, which hands it to each sandbox.
//!
//! `/dux-qt-worker FILE ARGUMENTS` calls `dqr_main` of the library FILE with FILE and ARGUMENTS, or becomes FILE if that
//! is a program of its own.
#![cfg_attr(target_os = "linux", no_main)]
#![allow(unsafe_code)]

#[cfg(target_os = "linux")]
#[allow(dead_code)]
mod names;

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
mod program {
    use std::ffi::{CStr, c_char, c_int, c_ulong, c_void};
    use std::io::Error;
    use std::ptr;

    use crate::names::WORKER_PROGRAM;

    const PR_SET_THP_DISABLE: c_int = 41;
    const RTLD_NOW: c_int = 2;
    const RTLD_GLOBAL: c_int = 0x100;

    unsafe extern "C" {
        fn dlerror() -> *const c_char;
        fn dlopen(file: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn execv(file: *const c_char, arguments: *const *const c_char) -> c_int;
        fn prctl(option: c_int, ...) -> c_int;
    }

    /// Without the standard library's own `main`, which changes what happens on SIGPIPE, also for what is started here.
    ///
    /// # Safety
    /// As the system calls it: `argv` holds `argc` C strings and then null.
    // SAFETY: a program has one `main`.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
        // SAFETY: there are `argc` of them, and they stay for as long as the process.
        let arguments = unsafe { std::slice::from_raw_parts(argv, usize::try_from(argc).unwrap_or(0)) };
        // The runtime starts programs of its own by the second name, which are to be what it is.
        match arguments {
            [name, _, ..] if [WORKER_PROGRAM, "/proc/self/exe"].map(str::as_bytes).contains(&text(*name)) => {
                load(argc, argv)
            }
            _ => 64,
        }
    }

    fn text(argument: *const c_char) -> &'static [u8] {
        // SAFETY: only called with arguments of this process, which are C strings and stay.
        unsafe { CStr::from_ptr(argument) }.to_bytes()
    }

    /// `argv` has at least a second string.
    fn load(argc: c_int, argv: *const *const c_char) -> c_int {
        // SAFETY: it has one more.
        let arguments = unsafe { argv.add(1) };
        // SAFETY: the same.
        let file = unsafe { *arguments };
        let (on, none): (c_ulong, c_ulong) = (1, 0);
        // Where the kernel gives out huge pages freely, each of a worker's many small heaps would hold a whole one.
        // SAFETY: changes nothing but that, with the five numbers it takes.
        unsafe { prctl(PR_SET_THP_DISABLE, on, none, none, none) };

        let path = text(file);
        let name = path.rsplit(|byte| *byte == b'/').next().unwrap_or(path);
        if !name.windows(3).any(|part| part == b".so") {
            // SAFETY: null ends the arguments.
            unsafe { execv(file, arguments) };
            eprintln!("{}: {}", String::from_utf8_lossy(path), Error::last_os_error());
            return 127;
        }

        // SAFETY: the runtime, whose start runs nothing that counts on this program.
        let library = unsafe { dlopen(file, RTLD_NOW | RTLD_GLOBAL) };
        let symbol = if library.is_null() {
            ptr::null_mut()
        } else {
            // SAFETY: an open library and a C string.
            unsafe { dlsym(library, c"dqr_main".as_ptr()) }
        };
        if symbol.is_null() {
            // SAFETY: says why one of the two failed.
            let reason = unsafe { dlerror() };
            let reason = if reason.is_null() { b"no dqr_main" } else { text(reason) };
            eprintln!("{}", String::from_utf8_lossy(reason));
            return 127;
        }
        // SAFETY: what include/dux-qt-runtime/dux_qt_runtime.h says it is.
        let run = unsafe {
            std::mem::transmute::<*mut c_void, unsafe extern "C" fn(c_int, *const *const c_char) -> c_int>(symbol)
        };
        // SAFETY: as it was given to this program, without the first.
        unsafe { run(argc - 1, arguments) }
    }
}
