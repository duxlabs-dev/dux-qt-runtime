import QtQuick
import QtQuick.Controls.Basic
Window {
    id: win
    width: 400; height: 400; visible: true
    Action { id: first; text: "first" }
    Action { id: second; text: "second" }
    Button { id: button; onClicked: console.log("clicked") }
    ComboBox { id: combo; editable: true; model: ["x", "y"]; onAccepted: console.log("accepted", currentIndex) }
    TextField { id: line; parent: null }
    TextField { id: other; parent: null }
    Dialog {
        id: dialog
        standardButtons: DialogButtonBox.Apply | DialogButtonBox.Reset | DialogButtonBox.Help
            | DialogButtonBox.Discard | DialogButtonBox.Ok | DialogButtonBox.Cancel
        onApplied: console.log("applied")
        onReset: console.log("reset")
        onHelpRequested: console.log("help")
        onDiscarded: console.log("discarded")
        onAccepted: console.log("dialog accepted")
        onRejected: console.log("dialog rejected")
    }
    DialogButtonBox { id: box; parent: null }
    DialogButtonBox { id: another; parent: null }
    function press(from, kinds) { for (const kind of kinds) from.standardButton(kind).click() }
    Component.onCompleted: {
        button.action = first
        button.action = null
        button.action = first
        first.trigger()
        button.action = second
        first.text = "changed"
        first.enabled = false
        first.trigger()
        console.log(button.text, button.enabled)
        button.action = first
        first.enabled = true
        first.trigger()
        console.log(button.text, button.enabled)

        combo.contentItem = line
        combo.contentItem = other
        combo.contentItem = line
        line.text = "y"
        line.accepted()
        other.text = "x"
        other.accepted()

        dialog.footer = box
        dialog.footer = another
        dialog.footer = box
        press(box, [DialogButtonBox.Apply, DialogButtonBox.Reset, DialogButtonBox.Help,
            DialogButtonBox.Discard, DialogButtonBox.Ok, DialogButtonBox.Cancel])
        console.log("replaced")
        press(another, [DialogButtonBox.Apply, DialogButtonBox.Ok])
        console.log("one in the header, one in the footer")
        dialog.header = another
        press(another, [DialogButtonBox.Apply, DialogButtonBox.Ok])
        press(box, [DialogButtonBox.Apply, DialogButtonBox.Ok])
        Qt.quit()
    }
}
