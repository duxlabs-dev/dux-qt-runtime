import QtQuick

Window {
    id: win
    visible: true; width: 120; height: 80
    property var input: ["key S ctrl", "key S", "key Escape", "key F5", "key K ctrl", "key B ctrl", "key K ctrl", "key X", "key Z ctrl+shift", "call off", "key S ctrl", "call accept", "key Escape", "key S ctrl"]
    property bool take: false
    function off() { save.enabled = false }
    function accept() { save.enabled = true; take = true }
    Item {
        focus: true
        Keys.onPressed: e => console.log("key", e.key, e.modifiers)
        Keys.onShortcutOverride: e => { if (take && e.key === Qt.Key_S) e.accepted = true }
    }
    Shortcut { id: save; sequence: "Ctrl+S"; onActivated: console.log("save"); onActivatedAmbiguously: console.log("ambiguous") }
    Shortcut { sequence: "Escape"; onActivated: console.log("escape") }
    Shortcut { sequence: StandardKey.Refresh; onActivated: console.log("refresh") }
    Shortcut { sequence: "Ctrl+K, Ctrl+B"; onActivated: console.log("chord") }
    Shortcut { sequences: [StandardKey.Redo, "X"]; onActivated: console.log("redo or x") }
}
