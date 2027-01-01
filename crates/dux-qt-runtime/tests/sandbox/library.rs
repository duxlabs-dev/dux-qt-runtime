//! A program whose only code of the runtime is in the library, as the shell is started.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::PathBuf;

pub const ARGUMENT: &str = "--open-library";

/// Where cargo has it, next to the tests or above them.
pub fn path() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    program.ancestors().skip(1).take(6).map(|dir| dir.join("libdux_qt_runtime.so")).find(|path| path.is_file())
}

/// Opens the library that the first argument names, and has it do what the others say.
pub fn run(arguments: &[String]) -> i32 {
    let arguments: Vec<CString> = arguments.iter().map(|argument| CString::new(argument.as_str()).unwrap()).collect();
    let words: Vec<*const c_char> = arguments.iter().map(|argument| argument.as_ptr()).collect();
    // SAFETY: the runtime's own library.
    let library = unsafe { libc::dlopen(words[0], libc::RTLD_NOW) };
    if library.is_null() {
        // SAFETY: there was an error just now, which is a C string until the next call.
        eprintln!("{:?}", unsafe { CStr::from_ptr(libc::dlerror()) });
        return 1;
    }
    // SAFETY: the library is open, and stays so.
    let main = unsafe { libc::dlsym(library, c"dqr_main".as_ptr()) };
    assert!(!main.is_null());
    // SAFETY: its header declares it as this.
    let main: unsafe extern "C" fn(c_int, *const *const c_char) -> c_int = unsafe { std::mem::transmute(main) };
    // SAFETY: as many C strings as it says, which stay there until it returns.
    unsafe { main(words.len() as c_int, words.as_ptr()) }
}
