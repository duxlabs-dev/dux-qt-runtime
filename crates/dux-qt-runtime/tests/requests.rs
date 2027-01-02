//! What another program asks for, and when it is done.
#![cfg(target_os = "linux")]

use std::fs::{self, Permissions};
use std::io::{BufRead, BufReader};
use std::ops::{Deref, DerefMut};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Config(tempfile::TempDir);

/// Ends with the test, also with one that fails.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

impl Deref for Running {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}

impl DerefMut for Running {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}

impl Config {
    fn new(shell: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("run")).unwrap();
        fs::set_permissions(dir.path().join("run"), Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.path().join("shell.qml"), shell).unwrap();
        Self(dir)
    }

    fn start(&self, arguments: &[&str]) -> Running {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"));
        let dir = self.0.path();
        command.arg("--no-color").arg("-p").arg(dir).args(arguments);
        command.env("HOME", dir).env("XDG_RUNTIME_DIR", dir.join("run"));
        command.env_remove("XDG_CACHE_HOME").env_remove("DUX_CACHE_DIR");
        command.env("QT_QPA_PLATFORM", "headless").env("DUX_PROFILE_NO_DRAW", "1");
        Running(command.stdout(Stdio::piped()).spawn().unwrap())
    }
}

/// The platform tells input that came before a request first, so a request must not slip in after the platform looked.
#[test]
fn a_request_during_a_wake_waits_for_the_next() {
    let config = Config::new(
        r#"import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
    function hold() {
        console.log("holding");
        const until = Date.now() + 1500;
        while (Date.now() < until) {}
        Qt.callLater(() => console.log("next wake"));
    }
    IpcHandler {
        target: "test"
        function start(): void { Qt.callLater(hold) }
        function ask(): void { console.log("asked") }
    }
}"#,
    );
    let mut running = config.start(&[]);
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines().map_while(Result::ok);
    let mut until = |any: &[&str]| lines.find_map(|l| any.iter().position(|text| l.contains(text)));
    assert!(until(&["Configuration Loaded"]).is_some());
    assert!(config.start(&["ipc", "call", "test", "start"]).wait().unwrap().success());
    assert!(until(&["holding"]).is_some());
    let mut asking = config.start(&["ipc", "call", "test", "ask"]);
    let order = [until(&["next wake", "asked"]), until(&["next wake", "asked"])];
    running.kill().unwrap();
    running.wait().unwrap();
    _ = asking.wait();
    assert_eq!(order, [Some(0), Some(1)]);
}

/// The worker can't open the pipe before somebody reads from it.
#[test]
fn quitting_waits_for_a_save() {
    let config = Config::new(
        r#"import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
    FileView { id: file; path: Quickshell.env("HOME") + "/saved"; preload: false; atomicWrites: false }
    Component.onCompleted: Qt.callLater(() => {
        file.setText("all of it");
        console.log("quitting");
        Qt.quit();
    })
}"#,
    );
    let saved = config.0.path().join("saved");
    assert!(Command::new("mkfifo").arg(&saved).status().unwrap().success());
    let mut running = config.start(&[]);
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines().map_while(Result::ok);
    assert!(lines.any(|l| l.contains("quitting")));
    std::thread::sleep(Duration::from_millis(700));
    assert!(running.try_wait().unwrap().is_none(), "it left without its save");
    assert_eq!(fs::read_to_string(saved).unwrap(), "all of it");
    assert!(running.wait().unwrap().success());
}

#[test]
fn saves_leave_no_file_and_no_thread_behind() {
    let config = Config::new(
        r#"import QtQuick
import Quickshell
import Quickshell.Io

ShellRoot {
    FileView { id: file; path: Quickshell.env("HOME") + "/saved"; preload: false; blockWrites: true }
    function save(): void {
        for (let i = 0; i < 40; i++)
            file.setText("save " + i);
    }
    IpcHandler {
        target: "test"
        function saves(): void { save(); console.log("saved") }
        function reload(): void { save(); Quickshell.reload(true) }
    }
}"#,
    );
    let mut running = config.start(&[]);
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines().map_while(Result::ok);
    let mut until = |text: &str| assert!(lines.any(|l| l.contains(text)), "no {text}");
    let ask = |what| assert!(config.start(&["ipc", "call", "test", what]).wait().unwrap().success());
    let process = PathBuf::from(format!("/proc/{}", running.id()));
    let left = || {
        let list = |of: &str| fs::read_dir(process.join(of)).unwrap().flatten().map(|e| e.path());
        let files = list("fd").filter_map(|f| fs::read_link(f).ok()).filter(|f| f.ends_with("saved (deleted)")).count();
        let names = list("task").filter_map(|t| fs::read_to_string(t.join("comm")).ok());
        (files, names.filter(|name| name.trim() == "closing").count())
    };
    let nothing_left = || {
        let end = Instant::now() + Duration::from_secs(10);
        while left() != (0, 0) {
            assert!(Instant::now() < end, "{:?} files and threads are left", left());
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    until("Configuration Loaded");
    ask("saves");
    until("saved");
    nothing_left();
    ask("reload");
    until("Configuration Loaded");
    nothing_left();
    assert_eq!(fs::read_to_string(config.0.path().join("saved")).unwrap(), "save 39");
}

/// Both could write the same folders. It doesn't matter here whether the worker can start.
#[test]
fn a_reload_ends_the_old_config_before_a_plugin_starts() {
    let config = Config::new(
        r#"import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Sandbox

ShellRoot {
    Component.onDestruction: console.log("old one gone")
    Sandbox {
        entry: "/nowhere/shell.qml"; running: true
        onRunningChanged: if (running) console.log("plugin starts")
        onErrorChanged: if (error) console.log("plugin starts")
    }
    IpcHandler { target: "test"; function reload(hard: bool): void { Quickshell.reload(hard) } }
}"#,
    );
    let mut running = config.start(&[]);
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines().map_while(Result::ok);
    let mut loaded = || lines.by_ref().take_while(|l| !l.contains("Configuration Loaded")).collect::<Vec<_>>();
    assert!(loaded().iter().any(|l| l.contains("plugin starts")));
    for hard in ["false", "true"] {
        assert!(config.start(&["ipc", "call", "test", "reload", hard]).wait().unwrap().success());
        let told = loaded();
        // The last, as the plugin before can have failed in the meantime.
        let at = |text| told.iter().rposition(|l| l.contains(text)).unwrap_or_else(|| panic!("no {text}: {told:?}"));
        assert!(at("old one gone") < at("plugin starts"), "hard: {hard}, {told:#?}");
    }
}

#[test]
fn a_test_waits_for_a_frame_of_a_quickshell_window() {
    let config = Config::new(
        r#"import QtQuick
import QtTest
import Quickshell

FloatingWindow {
    Rectangle { id: shown; anchors.fill: parent; color: "red" }
    TestCase {
        when: shown.width > 0
        function test_wait() {
            wait(100);
            shown.color = "green";
            console.log("waited:", waitForRendering(shown, 5000), waitForRendering(shown, 100));
            Qt.quit();
        }
    }
}"#,
    );
    let mut running = config.start(&[]);
    let mut lines = BufReader::new(running.stdout.take().unwrap()).lines().map_while(Result::ok);
    let waited = lines.find(|l| l.contains("waited:"));
    assert!(waited.as_ref().is_some_and(|l| l.contains("true false")), "{waited:?}");
}
