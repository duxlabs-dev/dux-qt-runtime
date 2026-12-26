//! What the library starts from itself has to work in a program that only loads it and has arguments of its own. This
//! test is such a program: it does nothing with an argument it doesn't know.
#![cfg(target_os = "linux")]

use std::process::Command;

const SHELL: &str = r#"
import Quickshell
import Quickshell.Services.Pam

ShellRoot {
    PamContext {
        id: pam
        property int attempts: 0
        configDirectory: Quickshell.env("DUX_TEST_HOST") + "/pam"
        config: "password"
        user: "root"
        Component.onCompleted: start()
        onPamMessage: if (responseRequired) respond(attempts ? "right" : "wrong")
        onError: error => console.log("error " + PamError.toString(error))
        onCompleted: result => {
            console.log("attempt " + ++attempts + ": " + PamResult.toString(result));
            attempts < 2 ? start() : Qt.quit();
        }
    }
}
"#;

#[test]
#[ignore = "a process that the test below starts, and that starts itself again"]
fn host() {
    let Some(dir) = std::env::var_os("DUX_TEST_HOST") else { return };
    let arguments = ["qs", "--no-color", "-p", &dir.to_string_lossy()].map(String::from);
    std::process::exit(dux_qt_runtime::run(&arguments));
}

#[test]
fn a_lock_screen_opens_in_a_program_that_loads_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../dux-services/tests/fixtures/pam-password.sh");
    std::fs::write(dir.path().join("shell.qml"), SHELL).unwrap();
    std::fs::create_dir(dir.path().join("pam")).unwrap();
    let config = format!("auth required pam_exec.so quiet expose_authtok {script}\n");
    std::fs::write(dir.path().join("pam/password"), config).unwrap();
    let out = Command::new("timeout")
        .arg("60")
        .arg(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "host", "--nocapture"])
        .envs(["DUX_TEST_HOST", "HOME", "XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "XDG_DATA_HOME"].map(|v| (v, dir.path())))
        .env("QT_QPA_PLATFORM", "headless")
        .output()
        .unwrap();
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // The module reports a script that refuses as an error of the system.
    let asked = log.contains("attempt 1: Error") && log.contains("error Failed to try authenticating");
    assert!(asked && log.contains("attempt 2: Success"), "{log}");
}
