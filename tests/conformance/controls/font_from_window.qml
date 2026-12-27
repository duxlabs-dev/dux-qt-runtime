import QtQuick
import QtQuick.Controls.Basic
ApplicationWindow {
    id: win
    width: 300
    height: 300
    visible: true
    font.pixelSize: 23
    header: ToolBar { ToolButton { id: tool } }
    Button { id: button }
    Item { Label { id: label } }
    Popup { id: popup; Label { id: inside } }
    Dialog { id: dialog; title: "a"; font.bold: true; standardButtons: Dialog.Ok; Label { id: said } }
    function say(what) {
        console.log(what, [tool, button, label, popup, inside, dialog, said, dialog.standardButton(Dialog.Ok)].map(i => i.font.pixelSize + (i.font.bold ? " bold" : "")).join(" | "))
    }
    Component.onCompleted: {
        say("start")
        win.font.pixelSize = 27
        say("changed")
        popup.open()
        dialog.open()
        say("open")
        Qt.quit()
    }
}
