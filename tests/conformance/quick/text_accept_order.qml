import QtQuick

Window {
    width: 300; height: 300; visible: true
    property var input: ["key Return", "call report", "key X", "call report", "key Backspace", "call report", "call area", "key Y", "call report", "key Backspace", "call report"]
    property var seen: []
    TextInput {
        id: line; focus: true; text: "ab"
        onAccepted: seen.push("accepted")
        onEditingFinished: seen.push("finished")
        onTextChanged: seen.push("text " + cursorPosition)
        onCursorPositionChanged: seen.push("cursor " + text)
    }
    TextEdit {
        id: edit; y: 40; text: "ab"
        onTextChanged: seen.push("text " + cursorPosition)
        onCursorPositionChanged: seen.push("cursor " + text)
    }
    function area() { edit.forceActiveFocus(); seen = [] }
    function report() { console.log(seen.join(", ")); seen = [] }
}
