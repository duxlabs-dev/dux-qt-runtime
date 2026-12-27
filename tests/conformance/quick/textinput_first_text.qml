import QtQuick

// A new field without a text has nothing to tell.
Window {
    visible: true
    property var input: ["wait 20", "call look"]
    function look() { console.log("done"); a.text = "x"; b.text = ""; b.text = "y" }
    TextInput { id: a; onTextChanged: console.log("input", text) }
    TextEdit { id: b; onTextChanged: console.log("edit", text) }
    TextInput { text: "given"; onTextChanged: console.log("given", text) }
    TextInput { text: ""; onTextChanged: console.log("empty", text) }
    TextInput { inputMask: "99-99"; onTextChanged: console.log("mask", text) }
}
