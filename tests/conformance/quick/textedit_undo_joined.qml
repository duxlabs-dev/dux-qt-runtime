import QtQuick

// In a TextEdit what is typed right after a selection went is undone before it.
Window {
    width: 300; height: 200; visible: true
    readonly property var pick: ["key Home", "key Right", "key Right shift", "key Right shift", "key Right shift"]
    property var input: [
        ...pick, "key Delete", "key A", "key B", "call now", "key Z ctrl", "call now", "key Z shift+ctrl", "call now", "call reset",
        ...pick, "key Backspace", "key A", "key Backspace", "call now", "key Z ctrl", "call now", "key Z ctrl", "call now", "call reset",
        ...pick, "key X ctrl", "key V ctrl", "call now", "key Z ctrl", "call now", "call reset",
        ...pick, "key Delete", "key Delete", "call now", "key Z ctrl", "call now", "call reset",
        ...pick, "key Delete", "key Left", "key A", "call now", "key Z ctrl", "call now", "key Z ctrl", "call now"]
    function now() { console.log(JSON.stringify(t.text), t.cursorPosition, JSON.stringify(t.selectedText), t.canUndo, t.canRedo) }
    function reset() { t.text = ""; t.text = "one two" }
    TextEdit { id: t; width: 200; focus: true; text: "one two" }
}
