import QtQuick
import QtQuick.Controls.Basic

Window {
    id: win
    visible: true
    width: 260; height: 180
    property var input: ["call run", "key A", "call report"]
    FocusScope {
        id: page
        focus: true
        Keys.onPressed: event => console.log("page key", event.key)
        Popup {
            id: popup
            parent: Overlay.overlay
            width: 120; height: 100
            focus: false
            modal: true
            closePolicy: Popup.NoAutoClose
            enter: Transition {}
            exit: Transition {}
            contentItem: FocusScope { id: body }
            onClosed: win.report()
        }
    }
    function report() {
        console.log(page.activeFocus, popup.focus, popup.activeFocus, body.activeFocus)
    }
    function run() {
        popup.open()
        report()
        body.forceActiveFocus(Qt.TabFocusReason)
        report()
        popup.close()
    }
}
