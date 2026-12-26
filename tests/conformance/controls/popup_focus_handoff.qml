import QtQuick
import QtQuick.Controls.Basic

Window {
    width: 260; height: 180; visible: true
    property var input: ["call open", "call pick", "wait 200", "call report",
                         "call dismiss", "key A", "call report"]
    FocusScope {
        id: page
        focus: true
        Keys.onPressed: e => console.log("page key", e.key)
        Popup {
            id: menu
            width: 80; height: 60
            focus: true
            enter: Transition {}
            exit: Transition { NumberAnimation { property: "opacity"; to: 0; duration: 50 } }
        }
        Popup {
            id: editor
            width: 120; height: 100
            focus: true
            enter: Transition {}
            exit: Transition {}
            contentItem: Item { id: field; focus: true }
        }
    }
    function open() { menu.open(); report() }
    function pick() { menu.close(); report(); editor.open(); report() }
    function report() { console.log(page.activeFocus, menu.activeFocus, field.activeFocus) }
    function dismiss() { editor.close() }
}
