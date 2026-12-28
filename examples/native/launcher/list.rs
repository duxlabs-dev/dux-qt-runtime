#[path = "results.rs"]
mod results;

use std::path::Path;

use dux_qt_runtime::native::engine::Obj;
use dux_qt_runtime::native::rune::{Color, TextStyle};
use dux_qt_runtime::native::{FontSpec, TextEngine, Theme, color, register_theme, text_style};
use dux_qt_runtime::{App, url_of};

#[derive(Default)]
pub struct Palette {
    ink: Color,
    secondary: Color,
    selected: Color,
    on_selected: Color,
    fallback: Color,
    on_fallback: Color,
    chip: Color,
    outline: Color,
    border: f32,
    outer: f32,
    inner: f32,
    tile: f32,
    hover: f32,
    press: f32,
    small: f32,
    medium: f32,
    line_gap: f32,
    pin: f32,
    faces: Faces,
}

struct Faces {
    caption: TextStyle,
    tile: TextStyle,
}

impl Default for Faces {
    fn default() -> Self {
        Self { caption: TextStyle::new(12., 400.), tile: TextStyle::new(12., 500.) }
    }
}

fn theme(source: &Obj, engine: &dyn TextEngine) -> Theme<Palette> {
    let get = |name| source.get_named(name).unwrap_or_default();
    let number = |name| get(name).number() as f32;
    let paint = |name| color(get(name).as_color().unwrap_or_default());
    let face = |size, weight| {
        let font = FontSpec {
            families: vec![get("fontFamily").text()],
            pixel_size: number(size),
            weight: number(weight) as u16,
            ..Default::default()
        };
        text_style(engine, &font)
    };
    let dark = !get("isLightMode").truthy();
    let symbols = FontSpec {
        families: vec!["DCommon Material Symbols Rounded".into()],
        pixel_size: number("iconSizeSmall"),
        axes: vec![(*b"FILL", 0.), (*b"GRAD", if dark { -25. } else { 0. }), (*b"opsz", 24.), (*b"wght", 400.)],
        ..Default::default()
    };
    Theme {
        dark,
        reduced_motion: get("reduceMotion").truthy(),
        body: face("fontSizeLarge", "fontWeightMedium"),
        icon: text_style(engine, &symbols),
        tokens: Palette {
            ink: paint("onSurface"),
            secondary: paint("onSurfaceVariant"),
            selected: paint("selectedContainer"),
            on_selected: paint("onSelectedContainer"),
            fallback: paint("primaryContainer"),
            on_fallback: paint("onPrimaryContainer"),
            chip: paint("chipSurface"),
            outline: paint("outlineMedium"),
            border: number("layerOutlineWidth"),
            outer: number("groupedListOuterRadius"),
            inner: number("groupedListInnerRadius"),
            tile: number("cornerRadiusL"),
            hover: number("stateLayerHover"),
            press: number("stateLayerPressed"),
            small: number("spacingS"),
            medium: number("spacingM"),
            line_gap: number("spacingXXS"),
            pin: number("iconSizeSmall"),
            faces: Faces {
                caption: face("fontSizeSmall", "fontWeight"),
                tile: face("fontSizeSmall", "fontWeightMedium"),
            },
        },
        ..Default::default()
    }
}

pub fn install(app: App, dir: &Path, original: bool) -> App {
    let list = url_of(&dir.join("Modals/DLauncherV2/ResultsList.qml"));
    let fallback = format!("{list}?original");
    let mut app = app.register(move |engine| {
        register_theme(engine, theme);
        results::Results::register(engine, "Companion");
        engine.register_document("Companion", "OriginalResults", &fallback);
        engine.register_embedded(
            "Companion",
            "SearchResults",
            "qrc:/companion/SearchResults.qml",
            include_str!("SearchResults.qml"),
        );
    });
    if !original {
        app = app.replace(&list, "Companion", "SearchResults");
    }
    app
}

#[cfg(test)]
mod tests {
    use dux_quick::access;
    use dux_scene::Size;

    const QML: &str = r#"
        import QtQuick
        import Companion
        Results {
            width: 400; height: 100
            sections: [{ first: 0, count: 1, columns: 1, pitch: 60, cellWidth: 400 }]
            model: [{ item: { name: "Books", subtitle: "Open library", _hName: "<b>Book</b>s", _hRich: true } }]
            selected: 0
            targetIndex: -1
        }
    "#;

    #[test]
    fn selection_is_announced_without_the_markup() {
        let (engine, scene, results) = crate::sample::show(QML, Size::new(400., 100.), |engine| {
            super::results::Results::register(engine, "Companion");
        });
        let tree = access::ask(&scene);
        let entry = tree.nodes.iter().find(|node| node.role == access::role::LIST_ITEM).unwrap();
        assert_eq!(entry.name, "Books");
        assert_eq!(entry.description, "Open library");
        assert!(entry.selected);
        results.destroy();
        engine.shut_down();
    }
}
