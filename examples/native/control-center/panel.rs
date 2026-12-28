#[path = "grid.rs"]
mod grid;

use std::path::Path;
use std::rc::Rc;

use dux_qt_runtime::native::rune::{Cursor, Cx, El, TextStyle, row, text};
use dux_qt_runtime::native::{Color, Events, QmlView, Theme, color};
use dux_qt_runtime::{App, url_of};

#[derive(QmlView)]
#[qml(instant, help, signal fn activated())]
struct PanelAction {
    glyph: Rc<str>,
    title: Rc<str>,
    icon_size: f32,
    radius: f32,
    background: Color,
    foreground: Color,
    outline: Color,
    stroke: f32,
    hover: f32,
    pressed: f32,
    #[qml(theme)]
    theme: Rc<Theme<crate::Palette>>,
    #[qml(events)]
    events: Events,
}

impl PanelAction {
    fn render(&self, cx: &mut Cx<Self>) -> El {
        let ink = color(self.foreground);
        let icon = TextStyle { size: self.icon_size, line_height: self.icon_size, ..self.theme.icon };
        cx.focus_ring(2., 2., ink);
        row()
            .key("action")
            .role("button")
            .label(self.title.to_string())
            .w_full()
            .h_full()
            .center()
            .fill(color(self.background))
            .radius(self.radius)
            .border(self.stroke, color(self.outline))
            .child(text(self.glyph.clone()).font(icon).color(ink))
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .help(self.title.to_string())
            .hover(ink.alpha(self.hover))
            .press(ink.alpha(self.pressed))
            .on_press(|s: &mut Self| s.activated())
    }
}

pub fn install(app: App, dir: &Path, original: bool) -> App {
    let content = url_of(&dir.join("Modules/ControlCenter/ControlCenterContent.qml"));
    let panel = url_of(&dir.join("Modules/ControlCenter/Panel.qml"));
    let mut app = app.register(move |engine| {
        grid::PanelGrid::register(engine, "Companion");
        PanelAction::register(engine, "Companion");
        engine.register_embedded("Companion", "Panel", &panel, include_str!("Panel.qml"));
    });
    if !original {
        app = app.replace(&content, "Companion", "Panel");
    }
    app
}

#[cfg(test)]
mod tests {
    use dux_quick::access;
    use dux_scene::{AccessAction, Size};

    const QML: &str = r#"
        import QtQuick
        import Companion
        PanelAction {
            width: 64; height: 48
            title: "Settings"
            glyph: "settings"
            iconSize: 24
            property int calls: 0
            onActivated: calls++
        }
    "#;

    #[test]
    fn the_reader_can_press_the_button_by_its_name() {
        let (engine, scene, action) = crate::sample::show(QML, Size::new(64., 48.), |engine| {
            super::PanelAction::register(engine, "Companion");
        });
        let tree = access::ask(&scene);
        let button = tree.nodes.iter().find(|node| node.role == access::role::BUTTON).unwrap();
        assert_eq!(button.name, "Settings");
        access::act(&scene, button.id, &AccessAction::Press);
        engine.poll();
        assert_eq!(action.get_named("calls").unwrap().number(), 1.);
        action.destroy();
        engine.shut_down();
    }
}
