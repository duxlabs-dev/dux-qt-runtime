mod agenda;
#[path = "../check.rs"]
mod check;
mod remote;
mod snackbar;

use std::path::PathBuf;
use std::rc::Rc;

use dux_qt_runtime::native::engine::Obj;
use dux_qt_runtime::native::rune::{Color, TextStyle};
use dux_qt_runtime::native::{FontSpec, Size, TextEngine, Theme, color, register_scroller, register_theme, text_style};
use dux_qt_runtime::{App, url_of};

const REMOTE: &str = "qrc:/companion/Remote.qml";
const SCROLLER: &str = "qrc:/companion/Scroller.qml";
const ICONS: &str = "DCommon Material Symbols Rounded";

#[derive(Default)]
struct Palette {
    accent: Color,
    on_accent: Color,
    surface: Color,
    raised: Color,
    ink: Color,
    faint: Color,
    toast: Color,
    on_toast: Color,
    card: Color,
    card_hover: Color,
    chosen: Color,
    rounding: f32,
    faces: Faces,
}

struct Faces {
    large: TextStyle,
    small: TextStyle,
}

impl Default for Faces {
    fn default() -> Self {
        Self { large: TextStyle::new(16., 500.), small: TextStyle::new(12., 400.) }
    }
}

fn theme(source: &Obj, text: &dyn TextEngine) -> Theme<Palette> {
    let read = |name: &str| source.get_named(name).unwrap_or_default();
    let paint = |name| color(read(name).as_color().unwrap_or_default());
    let font = |family: Rc<str>, size: &str, weight: &str| {
        let (pixel_size, weight) = (read(size).number() as f32, read(weight).number() as u16);
        text_style(text, &FontSpec { families: vec![family], pixel_size, weight, ..Default::default() })
    };
    let family = || read("fontFamily").text();
    let icon = FontSpec {
        families: vec![ICONS.into()],
        pixel_size: read("iconSizeSmall").number() as f32,
        axes: vec![(*b"FILL", 0.), (*b"opsz", 24.), (*b"wght", 400.)],
        ..Default::default()
    };
    Theme {
        body: font(family(), "fontSizeMedium", "fontWeight"),
        mono: font(read("monoFontFamily").text(), "fontSizeMedium", "fontWeightMedium"),
        icon: text_style(text, &icon),
        dark: !read("isLightMode").truthy(),
        tokens: Palette {
            accent: paint("primary"),
            on_accent: paint("primaryText"),
            surface: paint("surface"),
            raised: paint("surfaceContainerHigh"),
            ink: paint("surfaceText"),
            faint: paint("surfaceVariantText"),
            toast: paint("inverseSurface"),
            on_toast: paint("inverseOnSurface"),
            card: paint("surfaceContainerLow"),
            card_hover: paint("surfaceContainer"),
            chosen: paint("selectedContainer"),
            rounding: read("cornerRadiusM").number() as f32,
            faces: Faces {
                large: font(family(), "fontSizeLarge", "fontWeightMedium"),
                small: font(family(), "fontSizeSmall", "fontWeight"),
            },
        },
        ..Default::default()
    }
}

fn main() {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut has = |flag: &str| {
        let count = args.len();
        args.retain(|arg| arg != flag);
        args.len() < count
    };
    let (keeps_toast, keeps_agenda) = (has("--qml-toast"), has("--qml-agenda"));
    let Some(dir) = args.first().and_then(|dir| PathBuf::from(dir).canonicalize().ok()) else {
        eprintln!("usage: calendar [--qml-toast] [--qml-agenda] <dux-calendar>/quickshell");
        std::process::exit(2);
    };
    let mut app = App::new()
        .register(|engine| {
            register_theme(engine, theme);
            remote::RemoteView::register(engine, "Companion");
            snackbar::SnackbarView::register(engine, "Companion");
            engine.register_embedded("Companion", "Remote", REMOTE, include_str!("Remote.qml"));
            agenda::AgendaList::register(engine, "Companion");
            engine.register_embedded("Companion", "Scroller", SCROLLER, include_str!("Scroller.qml"));
            register_scroller(engine, SCROLLER);
            engine.register_embedded("Companion", "Agenda", "qrc:/companion/Agenda.qml", include_str!("Agenda.qml"));
            engine.register_embedded(
                "Companion",
                "Snackbar",
                "qrc:/companion/Snackbar.qml",
                include_str!("Snackbar.qml"),
            );
        })
        .toplevel::<remote::RemoteView>("dev.duxlabs.calendar.remote", "Native remote", Size::new(380., 520.), |e| {
            e.create(REMOTE)
        });
    if !keeps_agenda {
        app = app.replace(&url_of(&dir.join("Modules/views/AgendaView.qml")), "Companion", "Agenda");
    }
    if !keeps_toast {
        app = app.replace(&url_of(&dir.join("Widgets/Toast.qml")), "Companion", "Snackbar");
    }
    std::process::exit(check::check(
        app,
        &dir,
        keeps_agenda && keeps_toast,
        &["--qml-agenda", "--qml-toast"],
        include_bytes!("Check.qml"),
    ));
}
