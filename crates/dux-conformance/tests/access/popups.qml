import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: win
    visible: true; width: 600; height: 500; title: "Popups"
    Button { id: behind; text: "Behind"; width: 60; height: 20 }
    Popup { id: popup; modal: true; x: 100; width: 100; height: 40; contentItem: Label { text: "in popup" } }
    Dialog {
        id: dialog; modal: true; x: 100; y: 100; width: 200; height: 150; title: "Dialog"; header: Item {}
        contentItem: Item { Button { text: "Done"; width: 60; height: 20; focus: true; onClicked: dialog.close() } }
    }
    Menu { id: menu; modal: true; x: 300; width: 100; title: "Menu"; Action { text: "&One"; onTriggered: console.log("one") } MenuSeparator {} MenuItem { text: "Two"; checkable: true; onTriggered: console.log("two") } }
    ToolTip { id: tip; modal: true; text: "tip text"; x: 10; y: 300; width: 60; height: 20 }
}
//! e popup.enter = null; popup.exit = null; popup.open()
//! e popup.close(); dialog.enter = null; dialog.exit = null; dialog.open()
//! press Done
//! e menu.enter = null; menu.exit = null; menu.popup(300, 100)
//! press Two
//! e tip.enter = null; tip.exit = null; tip.open()
