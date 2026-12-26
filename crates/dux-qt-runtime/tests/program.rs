//! Runs the program itself on macOS.
#![cfg(target_os = "macos")]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

struct Config {
    dir: PathBuf,
}

struct Running {
    child: Child,
    lines: Receiver<String>,
}

impl Config {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        // The usual directory is too deep for the path of a socket.
        let dir = PathBuf::from(format!("/private/tmp/dux-run-{name}-{}", std::process::id()));
        _ = fs::remove_dir_all(&dir);
        let config = Self { dir };
        files.iter().for_each(|(path, text)| config.write(path, text));
        config
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.dir.join("shell").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"));
        command.arg("--no-color").arg("-p").arg(self.dir.join("shell")).args(arguments);
        command.env("HOME", &self.dir).env("TMPDIR", &self.dir).env_remove("XDG_RUNTIME_DIR");
        command.stdout(Stdio::piped()).stderr(Stdio::inherit());
        command
    }

    fn start(&self) -> Running {
        let mut child = self.command(&[]).spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|line| sender.send(line)));
        Running { child, lines }
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.dir);
    }
}

impl Running {
    /// The first line with this in it.
    fn wait(&self, text: &str) -> String {
        let mut seen = Vec::new();
        loop {
            match self.lines.recv_timeout(Duration::from_secs(20)) {
                Ok(line) if line.contains(text) => return line,
                Ok(line) => seen.push(line),
                Err(_) => panic!("never said {text:?}, but:\n{}", seen.join("\n")),
            }
        }
    }

    fn code(mut self) -> Option<i32> {
        self.child.wait().unwrap().code()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.child.kill();
    }
}

#[test]
fn a_config_runs_until_it_quits() {
    let config = Config::new(
        "quit",
        &[
            (
                "shell.qml",
                "//@ pragma Env GREETING = hello\nimport QtQuick\nimport Quickshell\nimport qs.Common\nShellRoot {\n\
                 property int bad: nope\n\
                 Timer { interval: 1; running: true; onTriggered: { console.info(Theme.text, Quickshell.shellDir); \
                 Qt.exit(3) } }\nComponent.onDestruction: console.log(\"bye\") }",
            ),
            (
                "Common/Theme.qml",
                "pragma Singleton\nimport Quickshell\nSingleton { property string text: Quickshell.env(\"GREETING\") }",
            ),
        ],
    );
    let running = config.start();
    assert_eq!(running.wait("scene"), "  WARN scene: @shell.qml[6:-1]: ReferenceError: nope is not defined");
    running.wait("Configuration Loaded");
    assert_eq!(running.wait("hello"), format!("  INFO qml: hello {}", config.dir.join("shell").display()));
    running.wait("bye");
    assert_eq!(running.code(), Some(3));
}

#[test]
fn members_that_hide_others_are_not_worth_a_word() {
    let config = Config::new(
        "overrides",
        &[
            (
                "shell.qml",
                "import QtQuick\nimport Quickshell\nShellRoot { Part {} Component.onCompleted: { \
                           console.warn(\"loaded\"); Qt.quit() } }",
            ),
            ("Part.qml", "import QtQuick\nItem { property int focusPolicy: 1 }"),
        ],
    );
    let running = config.start();
    assert_eq!(running.wait("WARN"), "  WARN qml: loaded");
}

#[test]
fn errors_end_the_first_start() {
    let config = Config::new(
        "errors",
        &[("shell.qml", "import Quickshell\nShellRoot { Broken {} }"), ("Broken.qml", "import Nope\nNope {}")],
    );
    let running = config.start();
    running.wait("Failed to load configuration");
    assert_eq!(running.wait("caused by"), " ERROR:   caused by @shell.qml[2:13]: Type Broken unavailable");
    assert_eq!(running.wait("caused by"), " ERROR:   caused by @Broken.qml[1:1]: module \"Nope\" is not installed");
    assert_eq!(running.code(), Some(255));
}

#[test]
fn a_change_reloads_and_an_error_keeps_the_old() {
    let shell = |text: &str| {
        format!(
            "import Quickshell\nShellRoot {{ Component.onCompleted: console.log(\"{text}\"); \
             Component.onDestruction: console.log(\"no more {text}\") }}"
        )
    };
    let config = Config::new("reload", &[("shell.qml", &shell("one"))]);
    let running = config.start();
    running.wait("Configuration Loaded");
    config.write("shell.qml", &shell("two"));
    running.wait("Reloading configuration...");
    running.wait("two");
    running.wait("no more one");
    running.wait("Configuration Loaded");
    config.write("shell.qml", "import Quickshell\nShellRoot { nope: 1 }");
    running.wait("caused by @shell.qml[2:13]");
    config.write("shell.qml", &shell("three"));
    running.wait("three");
    running.wait("no more two");

    let killed = config.command(&["kill"]).output().unwrap();
    assert!(killed.status.success(), "{}", String::from_utf8_lossy(&killed.stdout));
    running.wait("no more three");
    assert_eq!(running.code(), Some(0));
}

#[test]
fn others_reach_the_config() {
    let config = Config::new(
        "ipc",
        &[(
            "shell.qml",
            "import QtQuick\nimport Quickshell\nimport Quickshell.Io\nShellRoot { IpcHandler { target: \"count\"; \
             property int total: 40; signal changed(value: int)\n\
             function add(n: int): int { total += n; changed(total); return total } } }",
        )],
    );
    let running = config.start();
    running.wait("Configuration Loaded");
    let ask = |arguments: &[&str]| {
        let out = config.command(arguments).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
    };
    assert_eq!(ask(&["ipc", "prop", "get", "count", "total"]), "40");
    let mut waiting = config.command(&["ipc", "wait", "count", "changed"]).spawn().unwrap();
    // The client has no way to say that it listens, so signal until it heard one.
    while waiting.try_wait().unwrap().is_none() {
        ask(&["ipc", "call", "count", "add", "1"]);
    }
    let mut heard = String::new();
    waiting.stdout.take().unwrap().read_to_string(&mut heard).unwrap();
    let total: i32 = ask(&["ipc", "prop", "get", "count", "total"]).parse().unwrap();
    assert!(heard.trim().parse::<i32>().unwrap() > 40 && total > 40, "{heard}");
}

#[test]
#[ignore = "opens a window"]
fn an_item_for_a_root_gets_a_window() {
    let config = Config::new(
        "item",
        &[(
            "shell.qml",
            r#"import QtQuick
import QtQuick.Window
import Quickshell

Rectangle {
    id: root
    width: 120
    height: 80
    color: "teal"

    Timer {
        interval: 100
        running: true
        repeat: true
        onTriggered: {
            if (!root.Window.window?.visible)
                return;
            console.log("window", root.Window.window.width, root.Window.window.height);
            Qt.quit();
        }
    }
}
"#,
        )],
    );
    let running = config.start();
    assert!(running.wait("window").ends_with("window 120 80"));
    assert_eq!(running.code(), Some(0));
}
