//! A private loader directory keeps the compatibility name out of ldconfig's search path.
use std::fs;
use std::path::Path;

use crate::tools::{Result, cargo, root, step};

fn parse<'a>(args: &[&'a str]) -> Result<(&'a str, bool, bool)> {
    let (args, pack) = match args {
        [rest @ .., "--pack-relocations"] => (rest, true),
        _ => (args, false),
    };
    let (prefix, pgo) = match args {
        ["--prefix", dir] => (*dir, false),
        ["--prefix", dir, "--pgo"] | ["--pgo", "--prefix", dir] => (*dir, true),
        _ => ("", false),
    };
    if prefix.is_empty() || prefix.starts_with('-') {
        return Err(
            "cargo xtask install --prefix <folder> [--pgo] [--pack-relocations] [--compile <config> -o <folder>]"
                .into(),
        );
    }
    Ok((prefix, pgo, pack))
}

// Replace running binaries and links without writing through the destination.
fn replace(to: &Path, create: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    fs::create_dir_all(to.parent().expect("installation directory"))?;
    let temp = to.with_extension(format!("new-{}", std::process::id()));
    create(&temp)?;
    let result = fs::rename(&temp, to);
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    replace(to, |temp| {
        fs::File::create_new(temp)?;
        fs::copy(from, temp).map(|_| ()).inspect_err(|_| {
            let _ = fs::remove_file(temp);
        })
    })
}

fn install(build: &Path, prefix: &Path, from_lib: bool) -> std::io::Result<()> {
    crate::notices::write(&prefix.join("share/dux-qt-runtime")).map_err(std::io::Error::other)?;
    let executable = if from_lib { "dux_qt_runtime" } else { "dux-qt-runtime" };
    copy(&build.join(executable), &prefix.join("bin/dux-qt-runtime"))?;
    let lib = prefix.join("lib/dux-qt-runtime");
    copy(&build.join("libdux_qt_runtime.so"), &lib.join("libdux-qt-runtime.so.0"))?;
    #[cfg(unix)]
    replace(&lib.join("libdux-qt-runtime.so"), |temp| std::os::unix::fs::symlink("libdux-qt-runtime.so.0", temp))?;
    let pc = include_str!("../../dux-qt-runtime.pc.in")
        .replace("@LIBDIR@", "lib/dux-qt-runtime")
        .replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    replace(&prefix.join("lib/pkgconfig/dux-qt-runtime.pc"), |temp| {
        use std::io::Write;
        fs::File::create_new(temp)?.write_all(pc.as_bytes()).inspect_err(|_| {
            let _ = fs::remove_file(temp);
        })
    })?;
    for (from, to) in [
        ("include/dux-qt-runtime/dux_qt_runtime.h", "include/dux-qt-runtime/dux_qt_runtime.h"),
        ("LICENSE", "share/dux-qt-runtime/LICENSE"),
        ("LICENSE-GPL", "share/dux-qt-runtime/LICENSE-GPL"),
        ("vendor/rune-a11y/LICENSE", "share/dux-qt-runtime/rune-a11y/LICENSE"),
        ("vendor/rune-a11y/THIRD_PARTY_NOTICES.md", "share/dux-qt-runtime/rune-a11y/THIRD_PARTY_NOTICES.md"),
        ("docs/INSTALL.md", "share/dux-qt-runtime/INSTALL.md"),
        ("packaging/dux-rune-try", "bin/dux-rune-try"),
    ] {
        copy(&root().join(from), &prefix.join(to))?;
    }
    Ok(())
}

pub fn run(args: &[&str]) -> Result {
    let (options, package) = match args {
        [rest @ .., "--compile", config, "-o", dir] if !config.is_empty() && !dir.is_empty() => {
            (rest, Some((*config, *dir)))
        }
        _ => (args, None),
    };
    let (prefix, pgo, pack) = parse(options)?;
    if !cfg!(target_os = "linux") {
        return Err("install needs Linux. On macOS use cargo xtask bundle.".into());
    }
    if pack && !cfg!(target_env = "gnu") {
        return Err("--pack-relocations requires glibc 2.36 or later".into());
    }
    let build = if pgo {
        crate::release::dist(if pack { &["--pgo", "--pack-relocations"] } else { &["--pgo"] }, true)?
    } else {
        if pack {
            eprintln!("Packing with LLD. Both outputs require glibc 2.36 or later.");
            for kind in ["cdylib", "bin"] {
                let mut command =
                    cargo(["rustc", "--release", "--locked", "-p", "dux-qt-runtime", "--lib", "--crate-type", kind])?;
                crate::release::pack_relocations(&mut command);
                step("Build packed runtime", &mut command)?;
            }
        } else {
            step("Build runtime", &mut cargo(["build", "--release", "--locked", "-p", "dux-qt-runtime"])?)?;
        }
        root().join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into())).join("release")
    };
    install(&build, Path::new(prefix), pgo || pack).map_err(|e| format!("Installing into {prefix}: {e}"))?;
    if let Some((config, dir)) = package {
        step(
            "Compile QML",
            std::process::Command::new(Path::new(prefix).join("bin/dux-qt-runtime")).args([
                "--compile",
                config,
                "-o",
                dir,
            ]),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_destination() {
        assert_eq!(parse(&["--prefix", "my dir"]), Ok(("my dir", false, false)));
        assert_eq!(parse(&["--pgo", "--prefix", "tmp"]), Ok(("tmp", true, false)));
        assert_eq!(parse(&["--prefix", "tmp", "--pack-relocations"]), Ok(("tmp", false, true)));
        assert_eq!(parse(&["--prefix", "tmp", "--pgo", "--pack-relocations"]), Ok(("tmp", true, true)));
        assert!(parse(&["--prefix", "tmp", "--pack-relocations", "--pack-relocations"]).is_err());
        assert!(parse(&["--prefix", "--pgo"]).is_err());
        assert!(parse(&["--prefix", ""]).is_err());
        assert!(parse(&["--prefix", "tmp", "extra"]).is_err());
    }

    #[test]
    fn the_flake_hashes_a_locked_git_crate() {
        let [flake, lock] = ["flake.nix", "Cargo.lock"].map(|f| fs::read_to_string(root().join(f)).unwrap());
        let hashed = flake.split("outputHashes.\"").nth(1).unwrap().split('"').next().unwrap();
        let (name, version) = hashed.rsplit_once('-').unwrap();
        let package = format!("name = \"{name}\"\nversion = \"{version}\"\nsource = \"git+");
        let source = lock.split(&package).nth(1).expect("the hashed crate is in Cargo.lock").lines().next().unwrap();
        let revision = source.rsplit_once('#').unwrap().1.trim_end_matches('"');
        assert!(flake.contains(revision), "flake.nix has the hash of another revision than {revision}");
    }

    #[cfg(unix)]
    #[test]
    fn leaves_the_system_library_and_its_links_alone() {
        let dir = std::env::temp_dir().join(format!("dux-install-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let original = dir.join("qt");
        fs::write(&original, b"qt").unwrap();
        fs::write(dir.join("dux_qt_runtime"), b"bin").unwrap();
        fs::write(dir.join("libdux_qt_runtime.so"), b"rust").unwrap();
        fs::create_dir_all(dir.join("lib/dux-qt-runtime")).unwrap();
        let private = dir.join("lib/dux-qt-runtime/libdux-qt-runtime.so.0");
        std::os::unix::fs::symlink(&original, &private).unwrap();
        install(&dir, &dir, true).unwrap();
        assert_eq!(fs::read(&private).unwrap(), b"rust");
        assert_eq!(fs::read(&original).unwrap(), b"qt");
        assert!(!dir.join("lib/libdux-qt-runtime.so.0").exists());
        let linker = dir.join("lib/dux-qt-runtime/libdux-qt-runtime.so");
        assert_eq!(fs::read_link(&linker).unwrap(), Path::new("libdux-qt-runtime.so.0"));
        assert_eq!(fs::read(&linker).unwrap(), b"rust");
        let pc = fs::read_to_string(dir.join("lib/pkgconfig/dux-qt-runtime.pc")).unwrap();
        assert!(pc.lines().any(|line| line == "libdir=${prefix}/lib/dux-qt-runtime"));
        assert!(pc.lines().any(|line| line == concat!("Version: ", env!("CARGO_PKG_VERSION"))));
        assert!(!pc.contains('@'));
        let text = fs::read_to_string(dir.join("share/dux-qt-runtime/THIRD_PARTY_NOTICES.txt")).unwrap();
        for name in [
            "psychoscript ",
            "regress ",
            "AccessKit",
            "Inter-LICENSE",
            "IBMPlexMono-LICENSE",
            "Unicode",
            "Oxc",
            "ridiculous_fish",
        ] {
            assert!(text.contains(name), "{name}");
        }
        assert!(!text.contains("xtask v"));
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod trial {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::process::Command;

    use super::root;

    fn stub(path: &Path, body: &str) {
        fs::write(path, format!("#!/bin/bash\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn trial_copies_links_and_cleans_up_on_failure() {
        let home = std::env::temp_dir().join(format!("dux-trial-{}", std::process::id()));
        fs::create_dir(&home).unwrap();
        fs::create_dir_all(home.join(".config/dfiles")).unwrap();
        fs::create_dir(home.join("my ui")).unwrap();
        fs::write(home.join("source"), b"original").unwrap();
        fs::write(home.join("dfiles.path"), home.join("my ui").as_os_str().as_encoded_bytes()).unwrap();
        symlink("../source", home.join("my ui/shell.qml")).unwrap();
        symlink("missing", home.join("my ui/.qmlls.ini")).unwrap();
        symlink("../../source", home.join(".config/dfiles/settings")).unwrap();
        let _socket = UnixListener::bind(home.join("display")).unwrap();
        let script = home.join("dux-rune-try");
        fs::copy(root().join("packaging/dux-rune-try"), &script).unwrap();
        for (command, socket) in [("dbus-daemon", "bus"), ("dfiles", "dfiles-1.sock")] {
            stub(
                &home.join(command),
                &format!(
                    r#"ln -s wayland-0 "$XDG_RUNTIME_DIR/{socket}"
exec sleep 10"#
                ),
            );
        }
        stub(
            &home.join("dux-qt-runtime"),
            r#"test -S "$DFILES_SOCKET"
test "$1" = -p
test "$QS_APP_ID" = dev.duxlabs.files
test "$(cat "$2/shell.qml")" = original
echo edit > "$2/shell.qml"
echo edit > "$XDG_CONFIG_HOME/dfiles/settings"
echo "$XDG_CACHE_HOME"
exit 42"#,
        );
        let output = Command::new("bash")
            .arg(script)
            .arg("dfiles")
            .env_clear()
            .env("HOME", &home)
            .env("PATH", format!("{}:/usr/bin:/bin", home.display()))
            .env("XDG_RUNTIME_DIR", &home)
            .env("WAYLAND_DISPLAY", "display")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(42), "{output:?}");
        let cache = String::from_utf8(output.stdout).unwrap();
        assert!(cache.starts_with("/tmp/dux-try."));
        assert!(!Path::new(cache.trim()).parent().unwrap().exists());
        assert_eq!(fs::read(home.join("source")).unwrap(), b"original");
        fs::remove_dir_all(home).unwrap();
    }

    /// A home where systemd reads its units from `elsewhere`, and `state` tells how dms.service is.
    struct Home(std::path::PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let home = std::env::temp_dir().join(format!("dux-use-{name}-{}", std::process::id()));
            for folder in ["app/bin", "app/lib/dux-qt-runtime", "tools"] {
                fs::create_dir_all(home.join(folder)).unwrap();
            }
            let home = Self(home.canonicalize().unwrap());
            fs::write(home.0.join("app/lib/dux-qt-runtime/libdux-qt-runtime.so.0"), b"rust").unwrap();
            fs::copy(root().join("packaging/dux-rune-use"), home.0.join("app/bin/dux-rune-use")).unwrap();
            stub(&home.0.join("app/bin/dux-qt-runtime"), "test $1 = --check");
            stub(&home.0.join("tools/dms"), "echo Loaded runtime library path=$LD_LIBRARY_PATH/libdux-qt-runtime.so.0");
            stub(
                &home.0.join("tools/systemctl"),
                r#"units=$HOME/elsewhere/systemd/user
case $2 in
    show)
        case $4 in
            UnitPath) echo "/etc/systemd/user $units /usr/lib/systemd/user" ;;
            Environment) cat "$units"/dms.service.d/*.conf | sed -n 's/^Environment=//p' | tail -1 ;;
            ActiveState) cat "$HOME/state" ;;
            NRestarts) echo 0 ;;
        esac ;;
    is-active | is-enabled) test "$(cat "$HOME/state")" = active ;;
    try-restart)
        echo "$2" >> "$HOME/calls"
        if [[ -f $HOME/dies && -f $units/dms.service.d/zz-dux-rune.conf ]]; then echo failed > "$HOME/state"; fi ;;
    restart) echo "$2" >> "$HOME/calls"; echo active > "$HOME/state" ;;
esac"#,
            );
            home.is("active");
            home
        }

        fn is(&self, state: &str) {
            fs::write(self.0.join("state"), state).unwrap();
        }

        fn drop_in(&self, name: &str) -> std::path::PathBuf {
            self.0.join("elsewhere/systemd/user/dms.service.d").join(name)
        }

        /// Whether it went well, and all it said.
        fn run(&self, word: &str) -> (bool, String) {
            self.run_in("app", word)
        }

        fn run_in(&self, folder: &str, word: &str) -> (bool, String) {
            let path = format!("{}:/usr/bin:/bin", self.0.join("tools").display());
            let mut command = Command::new("bash");
            command.arg(self.0.join(folder).join("bin/dux-rune-use")).arg(word).env_clear();
            command.env("HOME", &self.0).env("PATH", path).env("DUX_RUNE_WAIT", "0");
            command.env("XDG_CONFIG_HOME", self.0.join("not this"));
            let output = command.output().unwrap();
            let said = [output.stdout, output.stderr].concat();
            (output.status.success(), String::from_utf8(said).unwrap())
        }

        fn restarts(&self) -> String {
            fs::read_to_string(self.0.join("calls")).unwrap_or_default().replace('\n', " ")
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_switch_writes_one_file_and_takes_it_back() {
        let home = Home::new("cycle");
        let file = home.drop_in("zz-dux-rune.conf");
        let dms = home.0.join("tools/dms");
        let loads = fs::read(&dms).unwrap();
        stub(&dms, "echo Loaded runtime library path=/usr/lib/libdux-qt-runtime.so.0.4");
        let (went, said) = home.run("on");
        assert!(!went && !file.exists(), "{said}");
        fs::write(&dms, loads).unwrap();

        assert!(home.run("off").1.contains("Nothing was changed"));
        assert_eq!(home.restarts(), "");
        for _ in 0..2 {
            let (went, said) = home.run("on");
            assert!(went && said.contains("dux-rune-use off"), "{said}");
            let written = fs::read_to_string(&file).unwrap();
            let folder = home.0.join("app/lib/dux-qt-runtime");
            assert!(written.ends_with(&format!("\n[Service]\nEnvironment=LD_LIBRARY_PATH={}\n", folder.display())));
            assert!(written.contains("delete this file"));
        }
        assert!(home.run("status").1.starts_with("on"));
        let (went, said) = home.run("off");
        assert!(went && !file.parent().unwrap().exists(), "{said}");
        assert!(home.run("status").1.starts_with("off"));
        assert!(!home.0.join("not this").exists());
    }

    #[test]
    fn the_switch_leaves_what_it_cannot_use() {
        let home = Home::new("other");
        home.is("inactive");
        let (went, said) = home.run("on");
        let instead = format!("env LD_LIBRARY_PATH={}/app/lib/dux-qt-runtime", home.0.display());
        assert!(went && said.contains(&instead) && !home.0.join("elsewhere").exists(), "{said}");

        home.is("active");
        let (mine, last) = (home.drop_in("mine.conf"), home.drop_in("zzz.conf"));
        fs::create_dir_all(mine.parent().unwrap()).unwrap();
        fs::write(&mine, "[Service]\nNice=1\n").unwrap();
        fs::write(&last, "[Service]\nEnvironment=LD_LIBRARY_PATH=/mine\n").unwrap();
        let (went, said) = home.run("on");
        assert!(!went && said.contains("Nothing was changed"), "{said}");
        assert_eq!(home.restarts(), "");
        fs::remove_file(last).unwrap();
        assert!(home.run("on").0 && home.run("off").0);
        assert_eq!(fs::read_dir(mine.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_shell_that_does_not_stay_up_gets_its_own_library_back() {
        let home = Home::new("dies");
        fs::write(home.0.join("dies"), "").unwrap();
        let (went, said) = home.run("on");
        assert!(!went && said.contains("its own library again"), "{said}");
        assert!(!home.drop_in("zz-dux-rune.conf").exists());
        assert_eq!(home.restarts(), "try-restart restart ");
    }

    #[test]
    fn the_switch_goes_back_from_a_folder_that_moved() {
        let home = Home::new("moved");
        symlink("app", home.0.join("link")).unwrap();
        assert!(home.run_in("link", "on").0);
        assert!(fs::read_to_string(home.drop_in("zz-dux-rune.conf")).unwrap().contains("/app/lib/"));
        fs::rename(home.0.join("app"), home.0.join("moved")).unwrap();
        let (_, said) = home.run_in("moved", "status");
        assert!(said.contains("is gone"), "{said}");
        assert!(home.run_in("moved", "off").0 && !home.drop_in("zz-dux-rune.conf").exists());
    }
}
