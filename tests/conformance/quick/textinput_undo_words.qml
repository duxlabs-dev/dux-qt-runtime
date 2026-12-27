import QtQuick

Window {
    id: win
    width: 300; height: 200; visible: true
    readonly property string erase: "key Backspace " + (Qt.platform.os === "osx" ? "alt" : "ctrl")
    property var input: [
        "key End",
        "key F5",
        erase,
        "key F5",
        erase,
        "key F5",
        "key Z ctrl",
        "key F5",
        "key Z ctrl",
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
