import QtQuick

Window {
    visible: true; width: 120; height: 80
    property var input: ["key A", "key Return", "key 5", "key Left", "key B shift", "key C ctrl", "key Escape"]
    Item {
        Keys.onPressed: e => console.log("parent", e.key, e.accepted)
        Keys.onReleased: e => console.log("parent released", e.key, e.accepted)
        Item {
            focus: true
            Keys.onPressed: e => console.log("pressed", e.key, JSON.stringify(e.text), e.modifiers, e.isAutoRepeat, e.accepted)
            Keys.onReturnPressed: e => { console.log("return", e.accepted); e.accepted = false }
            Keys.onDigit5Pressed: e => console.log("5", e.text)
            Keys.onLeftPressed: console.log("left")
            Keys.onEscapePressed: e => { console.log("escape"); e.accepted = false }
            Keys.onReleased: e => { if (e.key === Qt.Key_A) e.accepted = true }
            Keys.onShortcutOverride: e => console.log("override", e.key, e.accepted)
        }
    }
}
