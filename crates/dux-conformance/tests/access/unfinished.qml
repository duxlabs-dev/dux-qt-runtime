import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: win
    visible: true; width: 600; height: 500; title: "Popups"
    Button { id: behind; text: "Behind"; width: 60; height: 20 }
    Popup { id: popup; x: 100; width: 100; height: 40; contentItem: Label { text: "in popup" } }
    Dialog { id: dialog; x: 100; y: 100; width: 200; height: 150; title: "Dialog"; standardButtons: Dialog.Ok | Dialog.Cancel; Label { text: "in dialog"; width: 60; height: 20 } }
    Menu { id: menu; x: 300; width: 100; title: "Menu"; Action { text: "&One"; onTriggered: console.log("one") } MenuItem { text: "Two"; checkable: true; onTriggered: console.log("two") } MenuSeparator {} Menu { title: "Sub"; Action { text: "deep" } } }
    ToolTip { id: tip; text: "tip text"; x: 10; y: 300; width: 60; height: 20 }
    Drawer { id: drawer; width: 100; height: win.height; Label { text: "in drawer"; width: 40; height: 20 } }
    ComboBox { id: combo; x: 300; y: 300; width: 100; height: 30; model: ["one", "two"] }
}
//! e popup.enter = null; popup.exit = null; popup.open()
//! e popup.close(); dialog.enter = null; dialog.exit = null; dialog.open()
//! press Cancel
//! e dialog.modal = true; dialog.open()
//! e dialog.close(); menu.enter = null; menu.exit = null; menu.popup(300, 100)
//! press Two
//! e tip.enter = null; tip.exit = null; tip.open()
//! e tip.close(); combo.popup.enter = null; combo.popup.exit = null; combo.popup.open()
//! press two
