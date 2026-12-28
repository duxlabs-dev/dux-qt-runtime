#[path = "../check.rs"]
mod check;
#[path = "../launcher/list.rs"]
mod list;
mod notifications;
#[path = "../control-center/panel.rs"]
mod panel;
#[cfg(test)]
#[path = "../sample.rs"]
mod sample;

use std::path::PathBuf;

use dux_qt_runtime::App;
use list::Palette;

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let original = args.next_if(|arg| arg == "--qml").is_some();
    let Some(dir) = args.next().and_then(|dir| PathBuf::from(dir).canonicalize().ok()) else {
        eprintln!("usage: native-shell [--qml] <shell>/quickshell");
        std::process::exit(2);
    };
    let mut app = App::new();
    if !original {
        app = list::install(app, &dir, false);
        app = panel::install(app, &dir, false);
        app = notifications::install(app, &dir);
    }
    std::process::exit(check::check(app, &dir, original, &["--qml"], include_bytes!("Check.qml")));
}
