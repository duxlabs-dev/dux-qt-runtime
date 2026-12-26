import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 400
    height: 400
    property var input: ["press 100 100", "wait 20", "move 140 100", "wait 20", "move 140 140", "wait 20", "release 140 140", "wait 20"]
    T.Dial {
        width: 300
        height: 200
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3))
        onWrapped: d => console.log("wrapped", d)
        inputMode: T.Dial.Horizontal
    }
}
