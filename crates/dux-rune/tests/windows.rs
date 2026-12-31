//! Opens windows from inside callbacks, and on Windows uses one as a person would. It needs the main thread and shows
//! windows on the screen, so it runs only with `DUX_TEST_WINDOWS=1`.

#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
#[path = "common/callbacks.rs"]
mod callbacks;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
#[path = "common/ends.rs"]
mod ends;
#[cfg(windows)]
#[path = "common/hands.rs"]
mod hands;
#[path = "common/listed.rs"]
mod listed;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
#[path = "common/spec.rs"]
mod spec;

#[cfg(not(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11"))))]
fn main() {
    if listed::listed("windows") {
        return;
    }
    println!("skipped: requires macOS, Windows or the x11 feature");
}

#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
fn main() {
    if listed::listed("windows") {
        return;
    }
    if std::env::var_os("DUX_TEST_WINDOWS").is_none() {
        println!("skipped: it shows windows; run it with DUX_TEST_WINDOWS=1");
        return;
    }
    if let Ok(how) = std::env::var(END) {
        std::process::exit(ends::run(how == "panic"));
    }
    // A process has one event loop, so that each takes another.
    #[cfg(windows)]
    if std::env::var_os("DUX_TEST_HANDS").is_none() {
        let me = std::env::current_exe().expect("its own path");
        let status = std::process::Command::new(me).env("DUX_TEST_HANDS", "1").status().expect("itself");
        assert!(status.success(), "a window under the hands: {status}");
    } else {
        std::process::exit(hands::run());
    }
    let code = callbacks::run();
    println!("windows from callbacks: {}", if code == 0 { "ok" } else { "FAILED" });
    // In processes of their own, as each has only one loop. AppKit isn't done with its start by then.
    let ends = [("quit", ends::QUIT), ("panic", 101)].map(|(how, wanted)| {
        let test = std::env::current_exe().expect("this test");
        let mut child = std::process::Command::new(test);
        #[cfg(target_os = "linux")]
        child.env_remove("WAYLAND_SOCKET").env("WAYLAND_DISPLAY", "/dev/null/no-compositor");
        let ended = child.env(END, how).status().expect("another of it").code();
        println!("a {how} in the first frame: {}", if ended == Some(wanted) { "ok" } else { "FAILED" });
        ended == Some(wanted)
    });
    std::process::exit(if ends == [true, true] { code } else { 1 });
}

/// Has the test end in the first frame instead: `quit` or `panic`.
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
const END: &str = "DUX_TEST_END";
