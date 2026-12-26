import QtQuick
import QtQuick.Controls.Basic

Window {
    visible: true; width: 260; height: 160
    property var input: ["call report", "call openPopup", "call report", "key Escape", "call report",
                         "call openPopup", "click 220 120", "call report"]
    Item { id: original; focus: true }
    Popup {
        id: popup
        x: 10; y: 10; width: 100; height: 80
        focus: true
        enter: Transition {}
        exit: Transition {}
        Item { id: child; focus: true }
        onOpened: console.log("opened", activeFocus, child.activeFocus)
        onClosed: console.log("closed", activeFocus, original.activeFocus)
    }
    function openPopup() { popup.open() }
    function report() { console.log(popup.visible, popup.focus, popup.activeFocus, original.activeFocus, child.activeFocus) }
}
