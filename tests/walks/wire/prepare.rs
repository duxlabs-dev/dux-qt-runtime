// SPDX-License-Identifier: LGPL-3.0-only
//! Fresh copies, without the walk's QML probe. No IPC outside the fixture.
use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, symlink},
    path::PathBuf,
    process::Command,
};

fn main() {
    let root = PathBuf::from(env::var("HOME").unwrap()).join("dux-rune/ref");
    let walk = PathBuf::from(env::var("WALK_DIR").unwrap());
    assert!(walk.is_absolute());
    fs::DirBuilder::new().mode(0o700).create(&walk).unwrap();
    for d in ["bin", "bin/quiet", "lib-qt", "lib-ours", "runs", "src", "shelldata"] {
        fs::create_dir(walk.join(d)).unwrap()
    }
    for d in ["egl", "fonts", "glib-2.0", "glvnd", "icons", "mime", "vulkan"] {
        symlink(format!("/usr/share/{d}"), walk.join("shelldata").join(d)).unwrap();
    }
    for name in [
        "systemctl",
        "loginctl",
        "shutdown",
        "poweroff",
        "reboot",
        "halt",
        "pkill",
        "killall",
        "xdg-open",
        "gio",
        "firefox",
        "google-chrome",
        "chromium",
    ] {
        symlink("/bin/false", walk.join("bin/quiet").join(name)).unwrap()
    }
    for (src, dest) in [
        ("dux-shell/quickshell", "shell"),
        ("dux-calendar/quickshell", "calendar"),
        ("dux-files-recursive/quickshell", "files"),
        ("dux-qml-common", "dux-qml-common"),
    ] {
        assert!(
            Command::new("cp")
                .arg("-r")
                .arg(root.join(src))
                .arg(walk.join("src").join(dest))
                .status()
                .unwrap()
                .success()
        );
    }
    for name in ["dfiles", "dcal", "dms"] {
        fs::copy(root.join("services-oracle/go").join(name), walk.join("bin").join(name)).unwrap();
    }
    for name in ["walkdrive", "walktouch", "walkscreen", "walkguard", "libwalkfixture.so"] {
        fs::copy(PathBuf::from(env::var("DRIVER").unwrap()).join(name), walk.join("bin").join(name)).unwrap();
    }
    let qt = root.join("plugins-oracle/build/src");
    fs::copy(qt.join("dux-qt-runtime"), walk.join("bin/qt")).unwrap();
    fs::copy(qt.join("libdux-qt-runtime.so.0"), walk.join("lib-qt/libdux-qt-runtime.so.0")).unwrap();
    fs::copy("../../target/release/dux-qt-runtime", walk.join("bin/ours")).unwrap();
    let pam = walk.join("src/shell/assets/pam");
    assert!(pam.canonicalize().unwrap().starts_with(walk.canonicalize().unwrap()));
    for file in fs::read_dir(pam).unwrap().flatten() {
        assert!(file.file_type().unwrap().is_file());
        let rule = if file.file_name() == "login" {
            format!(
                "auth required pam_exec.so quiet expose_authtok {}\n",
                fs::canonicalize("../../crates/dux-services/tests/fixtures/pam-password.sh").unwrap().display()
            )
        } else {
            "auth required pam_deny.so\n".into()
        };
        fs::write(file.path(), rule).unwrap()
    }
}
