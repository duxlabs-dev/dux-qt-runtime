import QtQuick

// Undo and redo bring back the selection that was typed over or erased.
Window {
    id: win
    width: 300; height: 200; visible: true
    property var input: [
        "key Home",
        "key F5",
        "key Right",
        "key F5",
        "key Right shift",
        "key F5",
        "key A",
        "key F5",
        "key B",
        "key F5",
        "key Left",
        "key F5",
        "key C",
        "key F5",
        "key Z ctrl",
        "key F5",
        "key Z ctrl",
        "key F5",
        "key Z ctrl",
        "key F5",
        "key Z ctrl",
        "key F5",
        "key Z shift+ctrl",
        "key F5",
        "key Z shift+ctrl",
        "key F5",
        "key Z shift+ctrl",
        "key F5",
        "key Z shift+ctrl",
        "key F5",
        "key F6"]
    function say(what) {
        console.log(what, JSON.stringify(field.text), field.cursorPosition, JSON.stringify(field.selectedText), field.canUndo, field.canRedo)
    }
    TextInput {
        id: field
        width: 280; height: 100
        focus: true
        text: "one two three"

    }
    Shortcut { sequences: ["F5"]; context: Qt.ApplicationShortcut; onActivated: win.say("now") }
    Shortcut { sequences: ["F6"]; context: Qt.ApplicationShortcut; onActivated: Qt.quit() }
}
