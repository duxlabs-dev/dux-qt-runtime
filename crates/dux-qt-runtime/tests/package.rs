//! Package validation runs without loading a platform or starting an app.
use std::{fs, process::Command};

#[test]
fn optional_documents_are_reported_and_strict_can_reject_them() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("config");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("shell.qml"), "import QtQuick\nItem {}").unwrap();
    fs::write(dir.join("Optional.qml"), "import QtQuick\nUnknownWidget {}").unwrap();
    fs::write(dir.join("other.js"), "function (").unwrap();
    for (flag, code) in [("--verbose", 0), ("--strict", 1)] {
        let out = tmp.path().join(flag);
        let result = Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime"))
            .args(["--compile", flag])
            .arg(&dir)
            .arg("-o")
            .arg(&out)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.code(), Some(code), "{err}");
        for name in ["Optional.qml", "UnknownWidget", "other.js"] {
            assert!(err.contains(name), "{err}");
        }
    }
}
