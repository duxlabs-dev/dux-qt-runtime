import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 100 20", "wait 20", "move 170 100", "wait 20", "move 160 160", "wait 20", "move 130 190", "wait 20", "move 100 195", "wait 20", "move 70 190", "wait 20", "move 40 160", "wait 20", "move 30 100", "wait 20", "release 30 100", "wait 20"]
    T.Dial {
        width: 200
        height: 200
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3), angle.toFixed(1))
        onValueChanged: console.log("value", value.toFixed(3))
        onWrapped: d => console.log("wrapped", d)
        stepSize: 0.25
        snapMode: T.Dial.SnapAlways
    }
}
