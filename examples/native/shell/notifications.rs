use std::path::Path;
use std::rc::Rc;

use dux_qt_runtime::native::rune::{Cx, El, TextStyle, row, text};
use dux_qt_runtime::native::{Color, QmlView, Theme, color};
use dux_qt_runtime::{App, url_of};

use crate::Palette;

#[derive(QmlView)]
#[qml(snapshot)]
struct Bell {
    muted: bool,
    active: bool,
    unread: bool,
    icon_size: f32,
    diameter: f32,
    badge: Color,
    foreground: Color,
    highlight: Color,
    #[qml(theme)]
    theme: Rc<Theme<Palette>>,
}

impl Bell {
    fn render(&self, _: &mut Cx<Self>) -> El {
        let size = self.icon_size;
        let style = TextStyle { size, line_height: size, ..self.theme.icon };
        let glyph = if self.muted { "notifications_off" } else { "notifications" };
        let ink = if self.muted || self.active { self.highlight } else { self.foreground };
        let bell = row().size(size, size).center().child(text(glyph).font(style).color(color(ink)));
        if !self.unread {
            return bell;
        }
        let d = self.diameter;
        bell.child(row().absolute(size - d, 0.).size(d, d).radius(d / 2.).fill(color(self.badge)))
    }
}

pub fn install(app: App, dir: &Path) -> App {
    let button = url_of(&dir.join("Modules/DBar/Widgets/NotificationCenterButton.qml"));
    app.register(|engine| {
        Bell::register(engine, "Companion");
        engine.register_embedded(
            "Companion",
            "Notifications",
            "qrc:/companion/Notifications.qml",
            include_str!("Notifications.qml"),
        );
    })
    .replace(&button, "Companion", "Notifications")
}
