//! The small program that workers start as.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use dux_sandbox::program::{RUNTIME_LIBRARY, RUNTIME_PROGRAM, Runtime, WORKER_PROGRAM, bytes, runtime};

/// A folder that is gone at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("dux-sandbox-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn program(folder: &Path) -> PathBuf {
    let path = folder.join("worker");
    // Written here, a program that another test starts meanwhile could have it open, and then it can't be run.
    let mut writing = Command::new("sh");
    writing.args(["-c", "cat > \"$0\" && chmod +x \"$0\""]).arg(&path).stdin(Stdio::piped());
    let mut writing = writing.spawn().unwrap();
    writing.stdin.take().unwrap().write_all(bytes()).unwrap();
    assert!(writing.wait().unwrap().success());
    path
}

fn start(program: &Path, name: &str, arguments: &[&str]) -> Output {
    Command::new(program).arg0(name).args(arguments).output().unwrap()
}

#[test]
fn a_worker_runs_the_library_and_gets_its_arguments() {
    let folder = Folder::new("library");
    let program = program(&folder.0);
    let source = folder.0.join("library.rs");
    std::fs::write(
        &source,
        r#"#[unsafe(no_mangle)]
        pub unsafe extern "C" fn dqr_main(argc: i32, argv: *const *const std::ffi::c_char) -> i32 {
            for i in 0..argc as usize {
                println!("{}", unsafe { std::ffi::CStr::from_ptr(*argv.add(i)) }.to_str().unwrap());
            }
            7
        }"#,
    )
    .unwrap();
    // What it is isn't told by its name.
    let library = folder.0.join("runtime");
    let mut built = Command::new("rustc");
    built.args(["--edition=2024", "--crate-type=cdylib", "-o"]).arg(&library).arg(&source);
    assert!(built.status().unwrap().success());

    let library = library.to_str().unwrap();
    let output = start(&program, WORKER_PROGRAM, &[RUNTIME_LIBRARY, library, "--private-sandbox-worker", "3", "4"]);
    assert_eq!(String::from_utf8_lossy(&output.stdout), format!("{library}\n--private-sandbox-worker\n3\n4\n"));
    assert_eq!(output.status.code(), Some(7));
}

#[test]
fn a_shell_that_has_the_runtime_built_in_is_started_itself() {
    let folder = Folder::new("executable");
    let shell = folder.0.join("shell.so.1");
    std::os::unix::fs::symlink("/bin/sh", &shell).unwrap();
    let shell = shell.to_str().unwrap();
    let output =
        start(&program(&folder.0), WORKER_PROGRAM, &[RUNTIME_PROGRAM, shell, "-c", "echo $0 $1; exit 5", "3", "4"]);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "3 4\n");
    assert_eq!(output.status.code(), Some(5));
    let path = std::env::current_exe().unwrap().canonicalize().unwrap();
    assert_eq!(runtime(), Some(Runtime { kind: RUNTIME_PROGRAM, path }));
}

#[test]
fn a_runtime_that_is_gone_is_an_error() {
    let folder = Folder::new("gone");
    let program = program(&folder.0);
    for kind in [RUNTIME_LIBRARY, RUNTIME_PROGRAM] {
        let file = "/nowhere/runtime";
        let output = start(&program, WORKER_PROGRAM, &[kind, file]);
        assert_eq!(output.status.code(), Some(127), "{kind}");
        assert!(String::from_utf8_lossy(&output.stderr).contains(file), "{output:?}");
    }
}
