import QtQuick
import QtQuick.Controls.Basic

// A field tells of the text and the length it came with, once, when its handlers can use it.
Item {
    id: root

    component Edit: TextEdit {
        property string name
        onLengthChanged: console.log(name, "length", length, getText(0, length))
        onTextChanged: console.log(name, "text", length)
        Component.onCompleted: console.log(name, "completed")
    }
    component Area: TextArea {
        property string name
        onLengthChanged: console.log(name, "length", length, getText(0, length))
        onTextChanged: console.log(name, "text", length)
        Component.onCompleted: console.log(name, "completed")
    }

    Edit { text: "abc"; name: "literal" }
    Edit { text: ""; name: "empty" }
    Edit { name: "none" }
    Edit { textFormat: TextEdit.RichText; text: "<b>ab</b>c"; name: "rich" }
    Edit { textFormat: TextEdit.MarkdownText; text: "**ab**c"; name: "markdown" }
    Area { text: "abcd"; name: "area" }
    TextEdit { id: later; text: "pq" }
    Connections { target: later; function onLengthChanged() { console.log("connection", later.length) } }
    Component { id: made; Edit { text: "xy"; name: "made" } }

    Component.onCompleted: {
        made.createObject(root)
        made.createObject(root, { text: "xyz" })
        made.createObject(root, { text: Qt.binding(() => "bound") })
        made.createObject(root, { text: "" })
        Qt.quit()
    }
}
