import QtQuick

Window {
    id: win
    visible: true
    width: 300; height: 60
    readonly property string undo: "key Z ctrl"
    readonly property string redo: "key Z shift+ctrl"
    readonly property string told: "call look"
    property var input: ["wait 20", "key O", "key N", "key E", "key T", "key W", "key O", "key Home", "key End shift", told, "key C ctrl", "key X", told, undo, told, undo, told, redo, told, redo, told,
        "call second", "key O", "key N", "key E", "key Space", "key T", "key W", "key O", "key Space", "key T", "key H", "key R", "key E", "key E", "key Left shift", "key Left shift", "key Backspace", told, "key Left shift", "key Left shift", "key Backspace", told, undo, told, undo, told, redo, told, redo, told,
        "call third", "key O", "key N", "key E", "key T", "key W", "key O", "key A ctrl", "key X", told, undo, told, undo, told, redo, told, redo, told]
    property TextInput at: a
    function look() { console.log(JSON.stringify(at.text), at.cursorPosition, JSON.stringify(at.selectedText), at.canUndo, at.canRedo) }
    function second() { console.log("second"); at = b; b.forceActiveFocus() }
    function third() { console.log("third"); at = c; c.forceActiveFocus() }
    TextInput { id: a; focus: true }
    TextInput { id: b; y: 20 }
    TextInput { id: c; y: 40 }
}
