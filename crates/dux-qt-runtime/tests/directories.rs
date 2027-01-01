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

/// As in Qt, what is written to the files of a folder is no reason to look at it again. When there is a file more, the
/// view keeps its rows, which Qt makes again.
#[test]
fn a_view_on_a_folder_keeps_its_place() {
    const SHELL: &str = r#"
import QtQuick
import Quickshell
import Quickshell.Io
import Qt.labs.folderlistmodel
ShellRoot {
    FloatingWindow {
        implicitWidth: 200; implicitHeight: 200; visible: true
        ListView {
            id: view
            property int made: 0
            property int resets: 0
            property int looks: -1
            anchors.fill: parent
            cacheBuffer: 0 // Its rows would be made some time after the scrolling.
            currentIndex: -1 // Else the first row becomes the current one when a file comes, and is made for that.
            model: FolderListModel {
                folder: "file://" + Quickshell.env("HOME") + "/files"
                onModelReset: view.resets++
                onStatusChanged: {
                    if (status !== FolderListModel.Ready) return
                    if (++view.looks === 0) Qt.callLater(view.begin)
                    if (count === 101) Qt.callLater(view.end)
                }
            }
            delegate: Text { required property string fileName; height: 20; text: fileName; Component.onCompleted: view.made++ }
            function begin() {
                forceLayout(); contentY = 300; forceLayout()
                made = resets = 0
                writer.running = true
            }
            function end() {
                forceLayout()
                console.log("made", made, "resets", resets, "looks", looks, "at", contentY)
                Qt.quit()
            }
        }
    }
    Process {
        id: writer
        workingDirectory: Quickshell.env("HOME") + "/files"
        command: ["sh", "-c", "for i in 1 2 3 4 5 6 7 8 9 10; do echo x >> f120; sleep 0.03; done; mkdir z"]
    }
}"#;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    fs::write(root.join("shell.qml"), SHELL).unwrap();
    fs::create_dir(root.join("files")).unwrap();
    (100..200).for_each(|i| fs::write(root.join(format!("files/f{i}")), "").unwrap());
    let out = Command::new("timeout")
        .args(["60", env!("CARGO_BIN_EXE_dux-qt-runtime"), "--no-color", "-p"])
        .arg(root)
        .envs(["HOME", "XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"].map(|v| (v, root)))
        .env("QT_QPA_PLATFORM", "headless")
        .env("DUX_PROFILE_NO_DRAW", "1")
        .output()
        .unwrap();
    let log = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(log.contains("made 0 resets 0 looks 1 at 300"), "{log}");
}
