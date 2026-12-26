import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 100 100", "wait 20", "move 120 100", "wait 20", "move 150 60", "wait 20", "move 250 60", "wait 20", "move 100 60", "wait 20", "release 100 60", "wait 20"]
    T.Dial {
        width: 200
        height: 200
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3), angle.toFixed(1))
        onValueChanged: console.log("value", value.toFixed(3))
        onWrapped: d => console.log("wrapped", d)
        inputMode: T.Dial.Horizontal
        value: 0.3
    }
}
