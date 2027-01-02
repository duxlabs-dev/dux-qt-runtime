//! Compiles the small program that workers start as, which the library carries; see `program/main.rs`.

use std::env::{var, var_os};
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=program");
    println!("cargo::rerun-if-env-changed=DUX_WORKER_PROGRAM");
    println!("cargo::rerun-if-env-changed=RUSTC_WORKSPACE_WRAPPER");
    if var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let out = Path::new(&var_os("OUT_DIR").unwrap()).join("dux-qt-worker");
    // Clippy looks at it as at any other program, and runs where there is no linker for the system.
    if var_os("RUSTC_WORKSPACE_WRAPPER")
        .is_some_and(|w| Path::new(&w).file_stem().is_some_and(|w| w == "clippy-driver"))
    {
        std::fs::write(&out, "").unwrap();
        return;
    }
    if let Some(built) = var_os("DUX_WORKER_PROGRAM") {
        println!("cargo::rerun-if-changed={}", Path::new(&built).display());
        std::fs::copy(&built, &out).unwrap_or_else(|e| panic!("DUX_WORKER_PROGRAM, {}: {e}", built.display()));
        return;
    }
    let mut rustc = Command::new(var_os("RUSTC").unwrap());
    rustc.args(["program/main.rs", "--crate-name=dux_qt_worker", "--edition=2024", "--cap-lints=warn", "--target"]);
    rustc.arg(var_os("TARGET").unwrap()).arg("-o").arg(&out);
    for option in ["opt-level=s", "panic=abort", "lto=fat", "codegen-units=1", "strip=symbols"] {
        rustc.args(["-C", option]);
    }
    if let Some(linker) = var_os("RUSTC_LINKER") {
        let mut option = std::ffi::OsString::from("-Clinker=");
        option.push(linker);
        rustc.arg(option);
    }
    rustc.args(linking(&var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default()));
    let status = rustc.status().unwrap_or_else(|e| panic!("{rustc:?}: {e}"));
    assert!(status.success(), "{rustc:?}: {status}");
}

/// Of the flags for the crates, those the system needs to link a program at all.
fn linking(flags: &str) -> Vec<String> {
    let mut wanted = Vec::new();
    let mut flags = flags.split('\x1f');
    while let Some(flag) = flags.next() {
        let (kind, rest) = flag.split_at_checked(2).unwrap_or((flag, ""));
        if !matches!(kind, "-C" | "-L") {
            continue;
        }
        let value = if rest.is_empty() { flags.next().unwrap_or_default() } else { rest };
        if kind == "-L" || value.starts_with("link") {
            wanted.push(format!("{kind}{value}"));
        }
    }
    wanted
}
