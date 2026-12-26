import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 1 100 100", "wait 20", "touch move 1 100 130", "wait 20", "touch move 1 115 130", "wait 20", "touch move 1 125 130", "wait 20", "touch release 1 125 130", "wait 20"]
    T.Dial {
        inputMode: T.Dial.Horizontal
        width: 200
        height: 200
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3))
        onValueChanged: console.log("value", value.toFixed(3))
        onActiveFocusChanged: console.log("focus", activeFocus)
    }
}
