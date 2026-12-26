#![cfg(target_os = "linux")]

use std::{fs, process::Command};

#[test]
fn shell_directories_are_created_only_on_first_use() {
    for (read, expected) in [
        ("shellId", None),
        ("dataDir", Some("data")),
        ("statePath('file')", Some("state")),
        ("cacheDir", Some("cache")),
    ] {
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let shell = root.join("shell.qml");
        fs::write(&shell, format!("import QtQuick\nimport Quickshell\nShellRoot {{ Component.onCompleted: {{ console.log(Quickshell.{read}); Qt.quit() }} }}")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"))
            .args(["--no-color", "-p"])
            .arg(&shell)
            .env("QT_QPA_PLATFORM", "headless")
            .env("DUX_PROFILE_NO_DRAW", "1")
            .env("HOME", root)
            .env("XDG_RUNTIME_DIR", root)
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_STATE_HOME", root.join("state"))
            .output()
            .unwrap();
        let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{log}");
        for name in ["data", "state", "cache"] {
            let dir = root.join(name).join("quickshell/by-shell");
            assert_eq!(dir.exists(), expected == Some(name), "{read} created the wrong directories: {log}");
            if dir.exists() {
                let path = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
                assert!(log.contains(path.to_str().unwrap()), "{log}");
            }
        }
    }
}
