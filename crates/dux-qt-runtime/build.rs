//! Tells the program which commit it was built from, and what tells its build from others.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_owned())
}

/// Of all that decides whether a document is found free of mistakes, which goes by the types of every crate.
fn hash(path: &Path, hasher: &mut DefaultHasher) {
    if path.is_dir() {
        let mut entries: Vec<_> = path.read_dir().unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        entries.iter().for_each(|e| hash(e, hasher));
    } else {
        path.hash(hasher);
        std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).hash(hasher);
    }
}

fn build() -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut settings: Vec<_> = std::env::vars()
        .filter(|(name, _)| name.starts_with("CARGO_FEATURE_") || name == "TARGET" || name == "PROFILE")
        .collect();
    settings.sort();
    settings.hash(&mut hasher);
    let mut paths = vec!["../../Cargo.lock".into(), "../../vendor/psychoscript/src".into()];
    for crate_dir in Path::new("..").read_dir().unwrap() {
        let dir = crate_dir.unwrap().path();
        paths.extend(
            ["src", "qml", "build.rs", "Cargo.toml"].map(|name| dir.join(name)).into_iter().filter(|p| p.exists()),
        );
    }
    paths.sort();
    for path in paths {
        println!("cargo::rerun-if-changed={}", path.display());
        hash(&path, &mut hasher);
    }
    hasher.finish()
}

fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux" | "freebsd") => println!("cargo::rustc-cdylib-link-arg=-Wl,-soname,libdux-qt-runtime.so.0"),
        Ok("macos") => println!("cargo::rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libdux-qt-runtime.0.dylib"),
        _ => {}
    }
    println!("cargo::rustc-env=DUX_BUILD={:016x}", build());
    println!("cargo::rerun-if-env-changed=DUX_GIT_REVISION");
    let packaged = std::env::var("DUX_GIT_REVISION").ok();
    if packaged.is_none()
        && let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]).filter(|p| Path::new(p).exists())
    {
        println!("cargo::rerun-if-changed={log}");
    }
    let revision = packaged.or_else(|| git(&["rev-parse", "HEAD"])).unwrap_or_else(|| "unset".to_owned());
    println!("cargo::rustc-env=DUX_GIT_REVISION={revision}");
}
