import QtQuick

Item {
    TextEdit { text: "abc"; onTextChanged: console.log("edit", text, length) }
    TextEdit { text: ""; onTextChanged: console.log("empty", text) }
    TextEdit { property string from: "bound"; text: from; onTextChanged: console.log("bound", text) }
    TextEdit { objectName: "none"; onTextChanged: console.log("none", text) }
    TextInput { text: "abc"; onTextChanged: console.log("input", text) }
    TextInput { property string from: "bound"; text: from; onTextChanged: console.log("input bound", text) }
    Component.onCompleted: { console.log("done"); Qt.quit() }
}
