#[path = "../check.rs"]
mod check;
mod list;
#[cfg(test)]
#[path = "../sample.rs"]
mod sample;

use std::path::PathBuf;

use dux_qt_runtime::App;

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let original = args.next_if(|arg| arg == "--qml-list").is_some();
    let Some(dir) = args.next().and_then(|dir| PathBuf::from(dir).canonicalize().ok()) else {
        eprintln!("usage: launcher [--qml-list] <shell>/quickshell");
        std::process::exit(2);
    };
    let app = list::install(App::new(), &dir, original);
    std::process::exit(check::check(app, &dir, original, &["--qml-list"], include_bytes!("Check.qml")));
}
