import QtQuick

Window {
    width: 300; height: 100; visible: true
    property var input: ["call state", "call copy", "call state", "call lock", "call state",
                         "call unlock", "call state", "call copy", "call state"]
    function state() {
        console.log("input", line.activeFocus, line.canPaste, first,
                    "edit", doc.activeFocus, doc.canPaste, second)
    }
    function copy() {
        source.selectAll()
        source.copy()
        console.log("copied")
    }
    function lock() { line.readOnly = doc.readOnly = true }
    function unlock() { line.readOnly = doc.readOnly = false }
    property bool first: line.canPaste
    property bool second: doc.canPaste
    TextInput { id: source; focus: true; text: "words" }
    TextInput {
        id: line
        onCanPasteChanged: console.log("line", canPaste)
        onReadOnlyChanged: console.log("line readOnly", readOnly)
    }
    TextEdit {
        id: doc
        onCanPasteChanged: console.log("doc", canPaste)
        onReadOnlyChanged: console.log("doc readOnly", readOnly)
    }
    TextInput { onCanPasteChanged: console.log("signal", canPaste) }
}
