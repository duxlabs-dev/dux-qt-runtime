//! `menu.popup()` opens where the mouse is. Qt asks the system for that place, so the recorder can't show it.

use std::path::Path;
use std::rc::Rc;

use dux_conformance::{desktop::Desktop, files};
use dux_engine::{Atom, Engine};
use dux_quick::{host::Host, window};
use dux_scene::{Button, InputEvent, Modifiers, Point};

const CASE: &str = "import QtQuick
import QtQuick.Controls.Basic
Window {
    visible: true; width: 400; height: 400
    property string log
    Item {
        x: 10; y: 20; width: 300; height: 300
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.RightButton
            onPressed: { menu.popup(); log += menu.x + ' ' + menu.y + ';'; menu.close() }
        }
        Menu { id: menu; popupType: Popup.Item; enter: null; exit: null; MenuItem {} }
    }
}";

#[test]
fn a_menu_opens_at_the_pointer() {
    let file = std::env::temp_dir().join(format!("dux-menu-at-pointer-{}.qml", std::process::id()));
    std::fs::write(&file, CASE).unwrap();
    let platform = Desktop::new(Path::new("fonts"));
    let e = Engine::new(files::Files(None));
    e.provide(Rc::new(Host::new(platform.clone())));
    dux_quick::register(&e);
    dux_controls::register(&e);
    e.on_warning(|w| panic!("{w}"));
    let root = e.create(&format!("file://{}", file.display())).unwrap();
    std::fs::remove_file(file).unwrap();
    for _ in 0..5 {
        e.poll();
        platform.turn();
    }
    let scene = window::scene_of(&root).unwrap();
    let (button, modifiers) = (Button::RIGHT, Modifiers::default());
    for (pos, time_ms) in [(Point::new(60., 70.), 1000), (Point::new(200., 150.), 3000)] {
        scene.input(&InputEvent::PointerMove { pos, modifiers, time_ms });
        scene.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
        scene.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms });
    }
    assert_eq!(&*root.string(root.ty().slot(Atom::new("log")).unwrap()), "50 50;190 130;");
    root.destroy();
    e.shut_down()
}
