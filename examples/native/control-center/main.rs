#[path = "../check.rs"]
mod check;
mod panel;
#[cfg(test)]
#[path = "../sample.rs"]
mod sample;

use std::path::PathBuf;

use dux_qt_runtime::App;
use dux_qt_runtime::native::{FontSpec, Theme, register_theme, text_style};

type Palette = ();

fn main() {
    let mut args = std::env::args_os().skip(1).peekable();
    let original = args.next_if(|arg| arg == "--qml-content").is_some();
    let Some(dir) = args.next().and_then(|dir| PathBuf::from(dir).canonicalize().ok()) else {
        eprintln!("usage: control-center [--qml-content] <shell>/quickshell");
        std::process::exit(2);
    };
    let app = App::new().register(|engine| {
        register_theme(engine, |source, engine| {
            let dark = !source.get_named("isLightMode").unwrap_or_default().truthy();
            let font = FontSpec {
                families: vec!["DCommon Material Symbols Rounded".into()],
                pixel_size: 24.,
                axes: vec![(*b"FILL", 0.), (*b"GRAD", if dark { -25. } else { 0. }), (*b"opsz", 24.), (*b"wght", 400.)],
                ..Default::default()
            };
            Theme { dark, icon: text_style(engine, &font), tokens: (), ..Default::default() }
        });
    });
    let app = panel::install(app, &dir, original);
    std::process::exit(check::check(app, &dir, original, &["--qml-content"], include_bytes!("Check.qml")));
}
