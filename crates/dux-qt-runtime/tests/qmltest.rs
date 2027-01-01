//! Runs Qt Quick tests with the program. What it prints is compared with what Qt 6.12's qmltestrunner printed.
//! `DUX_QMLTESTRUNNER=/path/to/qmltestrunner cargo test -p dux-qt-runtime --test qmltest` records them again.
//! A new test needs an empty .txt first.
#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs, thread};

fn comparable(output: &str, dir: &str) -> String {
    let kept = |line: &&str| {
        // The last ones are of Vulkan drivers, of the system's fonts and places in Qt's own files.
        let others =
            ["Config", "***", "TU: error", "WARNING: radv", "Fontconfig warning", "   Loc: [qrc:/qt-project.org/"];
        let of_one_run = others.iter().any(|start| line.starts_with(start));
        !line.is_empty() && !of_one_run
    };
    output.replace(dir, "DIR").lines().filter(kept).map(|line| without_addresses(line) + "\n").collect()
}

fn without_addresses(line: &str) -> String {
    let line = line.rsplit_once(", ").filter(|(_, time)| time.ends_with("ms")).map_or(line, |(rest, _)| rest);
    let mut parts = line.split("0x");
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |all, part| all + "0x" + part.trim_start_matches(|c: char| c.is_ascii_hexdigit()))
}

fn failures(expected: &str) -> i32 {
    let totals = expected.lines().find(|line| line.starts_with("Totals")).unwrap();
    totals.split(", ").find_map(|part| part.strip_suffix(" failed")).unwrap().parse().unwrap()
}

fn is_recording() -> bool {
    env::var_os("DUX_QMLTESTRUNNER").is_some()
}

fn runner(test: &Path) -> Command {
    let mut run = match env::var_os("DUX_QMLTESTRUNNER") {
        Some(program) => Command::new(program),
        None => Command::new(env!("CARGO_BIN_EXE_dux-qt-runtime")),
    };
    if is_recording() {
        // Distributions may turn debug output off.
        run.env("QT_LOGGING_RULES", "qml.debug=true;js.debug=true;default.debug=true");
    } else {
        run.arg("test");
    }
    run.arg("-input").arg(test).env("QT_QPA_PLATFORM", "offscreen");
    run
}

/// The exit code and what was printed, for tests whose output differs from Qt's.
fn outcome(test: &str, functions: &[&str]) -> (Option<i32>, String) {
    let test = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/qmltest").join(test);
    let run = runner(&test).args(functions).output().unwrap();
    (run.status.code(), String::from_utf8_lossy(&[run.stdout, run.stderr].concat()).into_owned())
}

/// `tst_name.txt` is what a test printed, `tst_name.Fusion.txt` what it did in that style.
fn check(expected: &Path) {
    let dir = expected.parent().unwrap();
    let mut name = expected.file_stem().unwrap().to_str().unwrap().split('.');
    let test = dir.join(name.next().unwrap()).with_extension("qml");
    let mut run = runner(&test);
    if let Some(style) = name.next() {
        run.env("QT_QUICK_CONTROLS_STYLE", style);
    }
    let run = run.output().unwrap();
    let printed = [run.stdout, run.stderr].concat();
    let printed = comparable(&String::from_utf8_lossy(&printed), dir.to_str().unwrap());
    if is_recording() {
        assert_eq!(run.status.code(), Some(failures(&printed)), "{expected:?}");
        fs::write(expected, printed).unwrap();
        return;
    }
    let expected_text = fs::read_to_string(expected).unwrap();
    assert_eq!(printed, expected_text, "{expected:?}");
    assert_eq!(run.status.code(), Some(failures(&expected_text)), "{expected:?}");
}

#[test]
fn prints_what_qt_prints() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/qmltest");
    let mut tests: Vec<_> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
    tests.retain(|path| path.extension().is_some_and(|e| e == "txt"));
    assert!(!tests.is_empty());
    let next = AtomicUsize::new(0);
    let take = || {
        while let Some(test) = tests.get(next.fetch_add(1, Ordering::Relaxed)) {
            check(test);
        }
    };
    thread::scope(|s| (0..4).for_each(|_| _ = s.spawn(take)));
}

#[test]
fn many_failures_are_no_success() {
    assert_eq!(outcome("tst_failures_many.qml", &[]).0, Some(127));
}

#[test]
fn a_tag_that_no_row_has_is_an_error() {
    for missing in ["One::test_b:zzz", "One::test_a:zzz"] {
        let (code, printed) = outcome("tst_args.qml", &[missing]);
        assert!(code == Some(1) && printed.contains(missing), "{code:?} {printed}");
    }
    assert_eq!(outcome("tst_args.qml", &["One::test_b:y"]).0, Some(0));
}

#[test]
fn a_benchmark_skipped_in_init_does_not_run() {
    let (_, printed) = outcome("tst_benchmark_skips.qml", &[]);
    assert!(printed.contains("SKIP"), "{printed}");
    assert!(!["QDEBUG", "RESULT"].iter().any(|text| printed.contains(text)), "{printed}");
}

#[test]
fn waits_for_a_frame_of_a_window() {
    // Qt 6.12 refuses a window, against its own documentation.
    if !is_recording() {
        let (code, printed) = outcome("tst_frame_targets.qml", &[]);
        assert_eq!(code, Some(0), "{printed}");
    }
}
