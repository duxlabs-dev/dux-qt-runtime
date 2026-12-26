import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 400
    height: 400
    property var input: ["press 40 160", "wait 20", "move 160 80", "wait 20", "release 160 80", "wait 20"]
    T.Dial {
        width: 200
        height: 200
        onPressedChanged: console.log("pressed is", pressed)
        onMoved: console.log("moved", value.toFixed(3), position.toFixed(3))
        onWrapped: d => console.log("wrapped", d)
    }
}
