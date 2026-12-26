import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
Window {
    id: win
    visible: true; width: 300; height: 200
    property var input: ["call run", "key Left", "call report"]
    component B: T.CheckBox { width: 30; height: 30; focusPolicy: Qt.StrongFocus }
    B { id: outside; objectName: "outside" }
    Popup {
        id: p; padding: 0; enter: Transition {} exit: Transition {}
        contentItem: Item {
            implicitWidth: 100; implicitHeight: 40
            B { id: a; objectName: "a"; Keys.onLeftPressed: b.forceActiveFocus(Qt.TabFocusReason) }
            B { id: b; objectName: "b"; x: 40 }
        }
        onOpened: a.forceActiveFocus(Qt.TabFocusReason)
        onClosed: outside.forceActiveFocus()
    }
    function report() { console.log(outside.visualFocus, a.visualFocus, b.visualFocus, a.activeFocus, b.activeFocus, a.focusReason, b.focusReason, win.activeFocusItem.objectName) }
    function run() {
        outside.forceActiveFocus(Qt.TabFocusReason)
        report()
        p.open()
        report()
    }
}
