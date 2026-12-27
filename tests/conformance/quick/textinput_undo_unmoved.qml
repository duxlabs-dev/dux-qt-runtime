import QtQuick

// What doesn't move the cursor doesn't end what is typed for undo.
Window {
    id: win
    visible: true
    width: 300; height: 200
    readonly property string undo: "key Z ctrl"
    readonly property string redo: "key Z shift+ctrl"
    readonly property string told: "call look"
    property var input: ["wait 20"].concat(...["End", "Up", "Down", "Right", "End shift", "Right shift", "C ctrl", "Escape", "Delete"].map(k => ["call next", "key O", "key N", "key " + k, "key X", told, undo, told, redo, told]),
        ["call next", "key O", "key N", "key Home", "key Home", "key X", told, undo, told, undo, told, redo, redo, told],
        ["call next", "key O", "key N", "key Left", "key X", told, "key Right", "key Y", told, undo, undo, undo, told, redo, redo, redo, told],
        ["call next", "key O", "key N", "key Home", "key Backspace", "key X", told, undo, told],
        ["call next", "key O", "key N", "call same", "key X", told, undo, told], ["call next", "key O", "key N", "call unselect", "key X", told, undo, told])
    property int n: 0
    readonly property TextInput at: all.itemAt(n)
    function look() { console.log(JSON.stringify(at.text), at.cursorPosition, JSON.stringify(at.selectedText), at.canUndo, at.canRedo) }
    function next() { console.log(++n); at.forceActiveFocus() }
    function same() { at.cursorPosition = 2 }
    function unselect() { at.deselect() }
    Repeater { id: all; model: 20; TextInput { required property int index; y: index * 10; font.pixelSize: 8 } }
}
