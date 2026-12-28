#[path = "../check.rs"]
mod check;
mod rows;

use std::path::PathBuf;

use dux_qt_runtime::native::engine::{Obj, Value};
use dux_qt_runtime::native::rune::{Color, TextStyle};
use dux_qt_runtime::native::{FontSpec, TextEngine, Theme, color, register_theme, text_style};
use dux_qt_runtime::{App, url_of};

const LIST: &str = "qrc:/companion/FileList.qml";
const ICONS: &str = "DCommon Material Symbols Rounded";

#[derive(Default)]
struct Palette {
    accent: Color,
    ink: Color,
    faint: Color,
    selected: Color,
    on_selected: Color,
    target: Color,
    on_target: Color,
    emblem: Color,
    error: Color,
    ring: Color,
    ring_width: f32,
    ring_offset: f32,
    rounding: f32,
    hover: f32,
    press: f32,
    pending: f32,
    slack: f64,
    faces: Faces,
}

struct Faces {
    small: TextStyle,
    chevron: TextStyle,
}

impl Default for Faces {
    fn default() -> Self {
        Self { small: TextStyle::new(12., 400.), chevron: TextStyle::new(20., 400.) }
    }
}

fn theme(style: &Obj, text: &dyn TextEngine) -> Theme<Palette> {
    let read = |name: &str| style.get_named(name).unwrap_or_default();
    let paint = |name| color(read(name).as_color().unwrap_or_default());
    let number = |name| read(name).number() as f32;
    let is_light = read("isLightMode").truthy();
    let font = |size| {
        let families = vec![read("fontFamily").text()];
        let weight = read("fontWeight").number() as u16;
        text_style(text, &FontSpec { families, pixel_size: number(size), weight, ..Default::default() })
    };
    let icon = |size| {
        let grade = if is_light { 0. } else { -25. };
        let axes = vec![(*b"FILL", 0.), (*b"GRAD", grade), (*b"opsz", 24.), (*b"wght", 400.)];
        let families = vec![ICONS.into()];
        text_style(text, &FontSpec { families, pixel_size: number(size), axes, ..Default::default() })
    };
    let in_window = [Value::from(true)];
    let selected = style.engine().invoke(style, "selectedColor", &in_window).and_then(Result::ok).unwrap_or_default();
    Theme {
        body: font("fontSizeMedium"),
        icon: icon("iconSize"),
        dark: !is_light,
        tokens: Palette {
            accent: paint("primary"),
            ink: paint("surfaceText"),
            faint: paint("surfaceVariantText"),
            selected: color(selected.as_color().unwrap_or_default()),
            on_selected: paint("onSelectedContainer"),
            target: paint("primaryContainer"),
            on_target: paint("onPrimaryContainer"),
            emblem: paint("surfaceContainerLowest"),
            error: paint("error"),
            ring: paint("focusRingColor"),
            ring_width: number("focusRingWidth").round(),
            ring_offset: number("focusRingOffset"),
            rounding: number("groupedListInnerRadius"),
            hover: number("stateLayerHover"),
            press: number("stateLayerPressed"),
            pending: number("pendingOpacity"),
            slack: read("spacingXS").number(),
            faces: Faces { small: font("fontSizeSmall"), chevron: icon("iconSizeMedium") },
        },
        ..Default::default()
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let count = args.len();
    args.retain(|arg| arg != "--qml-list");
    let keeps_list = args.len() < count;
    let Some(dir) = args.first().and_then(|dir| PathBuf::from(dir).canonicalize().ok()) else {
        eprintln!("usage: files [--qml-list] <dux-files>/quickshell");
        std::process::exit(2);
    };
    let mut app = App::new().register(|engine| {
        register_theme(engine, theme);
        rows::FileRows::register(engine, "Companion");
        engine.register_embedded("Companion", "FileList", LIST, include_str!("FileList.qml"));
    });
    if !keeps_list {
        let list = dir.join("DCommon/FileBrowser/FileListView.qml");
        app = app.replace(&url_of(&list), "Companion", "FileList");
    }
    std::process::exit(check::check(app, &dir, keeps_list, &["--qml-list"], include_bytes!("Check.qml")));
}
