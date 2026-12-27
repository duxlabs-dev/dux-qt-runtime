//! The archive testers unpack. A container builds it against an old C library, in folders that don't name this machine.
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::tools::{Result, jobs, root, rustc, step};

const IMAGE: &str = "localhost/dux-rune-archive";
const GLIBC: (u32, u32) = (2, 36);

fn output(program: &str, args: &[&str]) -> Result<String> {
    Ok(crate::tools::output(Command::new(program).args(args).current_dir(root()))?.trim().to_owned())
}

fn mount(from: &Path, to: &str, writable: bool) -> String {
    format!("{}:{to}:{}", from.display(), if writable { "rw" } else { "ro" })
}

/// Installs into `out/<name>`.
fn build(out: &Path, name: &str, revision: &str, options: &[&str]) -> Result {
    let folder = root().join("packaging/archive");
    step("Build the image", Command::new("podman").args(["build", "-q", "-t", IMAGE]).arg(folder))?;
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .ok_or("no CARGO_HOME")?;
    let target = root().join("target/archive");
    fs::create_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    let host = crate::tools::host()?;
    let mut podman = Command::new("podman");
    podman.args(["run", "--rm", "--network", "none", "--cgroups", "disabled", "--security-opt", "label=disable"]);
    for (from, to, writable) in [
        (root(), "/build", false),
        (Path::new(&rustc(&["--print", "sysroot"])?), "/rust", false),
        (&cargo_home.join("registry"), "/cargo/registry", false),
        (&cargo_home.join("git"), "/cargo/git", false),
        (&target, "/target", true),
        (out, "/out", true),
    ] {
        podman.arg("--volume").arg(mount(from, to, writable));
    }
    let linker = format!("/rust/lib/rustlib/{host}/bin/gcc-ld");
    for variable in [
        &format!("PATH=/rust/bin:{linker}:/usr/bin:/bin"),
        &format!("DUX_GIT_REVISION={revision}"),
        &format!("CARGO_BUILD_JOBS={}", env::var("CARGO_BUILD_JOBS").or_else(|_| jobs().map(|n| n.to_string()))?),
        "CARGO_HOME=/cargo",
        "CARGO_TARGET_DIR=/target",
        "CARGO_INCREMENTAL=0",
        "CARGO_NET_OFFLINE=true",
    ] {
        podman.args(["--env", variable]);
    }
    podman.args(["--workdir", "/build", IMAGE, "cargo", "xtask", "install", "--prefix", &format!("/out/{name}")]);
    step("Build in the container", podman.args(options).arg("--pack-relocations"))
}

fn finish(folder: &Path) -> std::io::Result<()> {
    // The tester archive runs apps and leaves out the development files.
    fs::remove_dir_all(folder.join("include"))?;
    fs::remove_dir_all(folder.join("lib/pkgconfig"))?;
    fs::remove_file(folder.join("lib/dux-qt-runtime/libdux-qt-runtime.so"))?;
    fs::remove_file(folder.join("share/dux-qt-runtime/INSTALL.md"))?;
    let from = root().join("packaging");
    for (file, to) in [("archive/README.txt", "README.txt"), ("archive/default.nix", "nix/default.nix")] {
        fs::create_dir_all(folder.join(to).parent().expect("a folder"))?;
        fs::copy(from.join(file), folder.join(to))?;
    }
    fs::copy(from.join("dux-rune-use"), folder.join("bin/dux-rune-use")).map(|_| ())
}

fn files(folder: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() { files(&path, found)? } else { found.push(path) }
    }
    Ok(())
}

fn contains(bytes: &[u8], text: &str) -> bool {
    !text.is_empty() && bytes.windows(text.len()).any(|w| w.eq_ignore_ascii_case(text.as_bytes()))
}

/// The newest version of the C library that a program asks for.
fn needed_glibc(bytes: &[u8]) -> Option<(u32, u32)> {
    const PREFIX: &[u8] = b"GLIBC_2.";
    let starts = bytes.windows(PREFIX.len()).enumerate().filter(|(_, w)| *w == PREFIX);
    let versions = starts.filter_map(|(at, _)| {
        let digits = bytes[at + PREFIX.len()..].iter().take_while(|b| b.is_ascii_digit());
        digits.map(|b| char::from(*b)).collect::<String>().parse().ok()
    });
    versions.max().map(|minor| (2, minor))
}

fn inspect(folder: &Path, private: &[String]) -> Result {
    let mut all = Vec::new();
    files(folder, &mut all).map_err(|e| e.to_string())?;
    let mut wrong = Vec::new();
    for path in all {
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.strip_prefix(folder).unwrap_or(&path).display();
        // The licences name many people.
        let texts = if path.starts_with(folder.join("share")) { &private[1..] } else { private };
        wrong.extend(texts.iter().filter(|text| contains(&bytes, text)).map(|text| format!("{name} names {text}")));
        if bytes.starts_with(b"\x7fELF")
            && let Some((major, minor)) = needed_glibc(&bytes).filter(|needed| *needed > GLIBC)
        {
            wrong.push(format!("{name} needs glibc {major}.{minor}"));
        }
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong.join("\n")) }
}

/// What would tell who built this and where, the name of the user first.
fn private() -> Result<Vec<String>> {
    let known = |name: &str| {
        let value = env::var(name).ok().filter(|value| !value.is_empty());
        value.ok_or(format!("{name} is not set, so nothing can tell whether the archive names it."))
    };
    let mut texts = vec![known("USER")?, known("HOME")?, output("uname", &["-n"])?];
    texts.extend(output("git", &["config", "user.email"]));
    texts.push(root().display().to_string());
    Ok(texts)
}

pub fn run(args: &[&str]) -> Result {
    let (out, options) = match args {
        [out, options @ ..] if !out.starts_with('-') && matches!(options, [] | ["--pgo"]) => (out, options),
        _ => return Err("cargo xtask archive <folder> [--pgo]".into()),
    };
    if !output("git", &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err("Commit first. The archive names the revision it was built from.".into());
    }
    let revision = output("git", &["rev-parse", "HEAD"])?;
    let name = format!("dux-rune-{}-{}", &revision[..8], env::consts::ARCH);
    let out = Path::new(out);
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let out = out.canonicalize().map_err(|e| e.to_string())?;
    let folder = out.join(&name);
    if folder.exists() {
        return Err(format!("{} is there already.", folder.display()));
    }
    let private = private()?;
    build(&out, &name, &revision, options)?;
    finish(&folder).map_err(|e| e.to_string())?;
    inspect(&folder, &private)?;
    let time = output("git", &["log", "-1", "--format=@%ct"])?;
    let mut tar = Command::new("tar");
    tar.current_dir(&out).args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mode=go-w"]);
    step("Pack", tar.args(["--mtime", &time, "-cJf", &format!("{name}.tar.xz"), &name]))?;
    eprintln!("{}\nIt offers no source yet. See docs/ARCHIVE.md.", out.join(format!("{name}.tar.xz")).display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_must_not_go_out() {
        let dir = env::temp_dir().join(format!("dux-archive-{}", std::process::id()));
        fs::create_dir_all(dir.join("lib")).unwrap();
        fs::write(dir.join("README"), "For everyone. GLIBC_2.99").unwrap();
        fs::write(dir.join("lib/a.so"), b"\x7fELF\0GLIBC_2.4\0GLIBC_2.36\0").unwrap();
        let private = ["somebody".to_owned(), "/home/somebody".to_owned(), String::new()];
        fs::create_dir(dir.join("share")).unwrap();
        fs::write(dir.join("share/LICENSE"), "Copyright Somebody Else").unwrap();
        assert_eq!(inspect(&dir, &private), Ok(()));
        fs::write(dir.join("lib/a.so"), b"\x7fELF\0GLIBC_2.44\0/home/Somebody/.cargo\0").unwrap();
        let wrong = "lib/a.so names somebody\nlib/a.so names /home/somebody\nlib/a.so needs glibc 2.44";
        assert_eq!(inspect(&dir, &private), Err(wrong.into()));
        fs::remove_dir_all(dir).unwrap();
    }
}
