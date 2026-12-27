//! Entry points declared in include/dux-qt-runtime/dux_qt_runtime.h.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int};
use std::panic::catch_unwind;
use std::sync::Mutex;

use dux_scene::AppEvent;

const VERSION: &CStr = match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
    Ok(version) => version,
    Err(_) => panic!(),
};
const REVISION: &CStr = match CStr::from_bytes_with_nul(concat!(env!("DUX_GIT_REVISION"), "\0").as_bytes()) {
    Ok(revision) => revision,
    Err(_) => panic!(),
};

/// Runs the command line on the calling thread, which has to be the main one, and returns the exit code.
///
/// # Safety
/// `argv` holds `argc` C strings that nobody changes meanwhile.
// SAFETY: the name belongs to this library's interface; nothing else in a process has it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dqr_main(argc: c_int, argv: *const *const c_char) -> c_int {
    let argument = |i| {
        #[expect(
            clippy::multiple_unsafe_ops_per_block,
            reason = "the string and its place in the array are one promise"
        )]
        // SAFETY: the caller gives `argc` strings, and `i` is below that.
        unsafe { CStr::from_ptr(*argv.add(i)) }.to_string_lossy().into_owned()
    };
    let arguments: Vec<String> = (0..usize::try_from(argc).unwrap_or(0)).map(argument).collect();
    #[cfg(unix)]
    outlive_readers();
    // The panic was printed, and must not leave through a caller that isn't Rust.
    catch_unwind(|| crate::run(&arguments)).unwrap_or(-1)
}

/// Rust ignores SIGPIPE only before a `main` of its own. Without that, a program that ends while it pastes what was
/// copied here takes this one with it.
#[cfg(unix)]
fn outlive_readers() {
    // SAFETY: all zeros are a valid value of the C struct.
    let mut now: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: only reads what is set, into a struct of ours.
    let known = unsafe { libc::sigaction(libc::SIGPIPE, std::ptr::null(), &raw mut now) } == 0;
    if known && now.sa_sigaction == libc::SIG_DFL {
        // SAFETY: ignoring it runs no code of ours in a handler.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
    }
}

#[cfg(unix)]
#[test]
fn a_reader_that_ends_is_an_error_and_not_our_end() {
    use std::io::Write;

    // SAFETY: as a program that isn't Rust starts.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    outlive_readers();
    let (reader, mut writer) = std::io::pipe().unwrap();
    drop(reader);
    assert_eq!(writer.write(b"x").unwrap_err().kind(), std::io::ErrorKind::BrokenPipe);
}

// SAFETY: as above.
#[unsafe(no_mangle)]
pub extern "C" fn dqr_version() -> *const c_char {
    VERSION.as_ptr()
}

// SAFETY: as above.
#[unsafe(no_mangle)]
pub extern "C" fn dqr_git_revision() -> *const c_char {
    REVISION.as_ptr()
}

/// What the system tells the app and only the program around it can answer. `text` holds for the call.
type AppHandler = extern "C" fn(event: c_int, text: *const c_char);

static HANDLER: Mutex<Option<AppHandler>> = Mutex::new(None);

/// Has `handler` called, on the main thread, with
/// - 1 when the app is opened again: a click on its Dock icon,
/// - 2 for each link or file the system opens with the app, `text` being its URL,
/// - 3 when the desktop turns `dark` or `light`, which `text` says.
///
/// Beyond dux-qt-runtime's interface, so callers look whether it is there.
// SAFETY: as above.
#[unsafe(no_mangle)]
pub extern "C" fn dqr_set_app_handler(handler: Option<AppHandler>) {
    *HANDLER.lock().unwrap_or_else(|e| e.into_inner()) = handler;
}

/// Tells the program around this library, if it listens.
pub(crate) fn tell(event: &AppEvent, dark: impl FnOnce() -> Option<bool>) {
    let handler = *HANDLER.lock().unwrap_or_else(|e| e.into_inner());
    let Some(handler) = handler else { return };
    let send = |event, text: &str| {
        if let Ok(text) = CString::new(text) {
            handler(event, text.as_ptr());
        }
    };
    match event {
        AppEvent::Reopen => send(1, ""),
        AppEvent::OpenUrls(urls) => urls.iter().for_each(|url| send(2, url)),
        AppEvent::ColorSchemeChanged => {
            if let Some(dark) = dark() {
                send(3, if dark { "dark" } else { "light" });
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TOLD: Mutex<Vec<(c_int, String)>> = Mutex::new(Vec::new());

    extern "C" fn note(event: c_int, text: *const c_char) {
        // SAFETY: `tell` passes a C string.
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
        TOLD.lock().unwrap().push((event, text));
    }

    #[test]
    fn the_program_around_hears_what_it_can_answer() {
        let all = || {
            tell(&AppEvent::Reopen, || None);
            tell(&AppEvent::OpenUrls(vec!["webcal://a/b".into(), "file:///a%20b.ics".into()]), || None);
            tell(&AppEvent::ColorSchemeChanged, || Some(true));
            tell(&AppEvent::ColorSchemeChanged, || None);
            tell(&AppEvent::ScreensChanged, || None);
        };
        all();
        assert!(TOLD.lock().unwrap().is_empty());
        dqr_set_app_handler(Some(note));
        all();
        dqr_set_app_handler(None);
        all();
        let told = [(1, ""), (2, "webcal://a/b"), (2, "file:///a%20b.ics"), (3, "dark")];
        assert_eq!(*TOLD.lock().unwrap(), told.map(|(event, text)| (event, text.to_owned())));
    }

    #[test]
    fn the_version_is_the_one_configs_check() {
        let (major, minor, patch) = dux_services::debuginfo::VERSION;
        assert_eq!(VERSION.to_str(), Ok(&*format!("{major}.{minor}.{patch}")));
    }
}
