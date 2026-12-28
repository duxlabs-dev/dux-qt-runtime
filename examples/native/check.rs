use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Output};

use dux_qt_runtime::App;

const CHILD: &str = "DUX_NATIVE_CHECK_CHILD";

fn diagnostics(log: &str) -> BTreeSet<String> {
    log.lines()
        .map(str::trim_start)
        .filter(|line| matches!(line.split([' ', ':']).next(), Some("WARN" | "ERROR" | "FATAL")))
        .map(|line| {
            let Some((before, rest)) = line.split_once("(0x") else { return line.to_owned() };
            let Some((address, after)) = rest.split_once(')') else { return line.to_owned() };
            if address.bytes().all(|c| c.is_ascii_hexdigit()) {
                return format!("{before}(){after}");
            }
            line.to_owned()
        })
        .collect()
}

fn run(mut command: Command, mode: &str) -> BTreeSet<String> {
    let Output { status, stdout, stderr } = command.env(CHILD, mode).output().expect("run example check");
    let log = format!("{}\n{}", String::from_utf8_lossy(&stdout), String::from_utf8_lossy(&stderr));
    if !status.success() {
        eprint!("{log}");
        std::process::exit(status.code().unwrap_or(1));
    }
    diagnostics(&log)
}

pub fn check(app: App, dir: &Path, original: bool, flags: &[&str], fixture: &[u8]) -> i32 {
    let file = dir.join("shell.qml");
    if std::env::var_os(CHILD).is_some() {
        return app.run_args(&[
            "app".into(),
            "--no-color".into(),
            "--path".into(),
            file.to_string_lossy().into_owned(),
        ]);
    }
    if original || !std::fs::read(&file).is_ok_and(|bytes| bytes == fixture) {
        return app.run(file);
    }

    let executable = std::env::current_exe().expect("example executable");
    let mut baseline = Command::new(&executable);
    baseline.args(flags).arg(dir).env_remove("CHECK_PICTURES");
    let allowed = run(baseline, "qml");
    let mut native = Command::new(executable);
    native.args(std::env::args_os().skip(1));
    let actual = run(native, "native");
    let mut exit = 0;
    for message in actual.difference(&allowed) {
        eprintln!("{message}");
        exit = 1;
    }
    exit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_diagnostics_absent_from_the_original_fail_the_check() {
        let qml = diagnostics("  WARN socket: Socket(0xabc) missing\n INFO: started");
        let native =
            diagnostics("  WARN socket: Socket(0x129) missing\n ERROR: failed\n WARN scene: TypeError: glyphFor");
        let new: Vec<_> = native.difference(&qml).map(String::as_str).collect();
        assert_eq!(new, ["ERROR: failed", "WARN scene: TypeError: glyphFor"]);
    }
}
