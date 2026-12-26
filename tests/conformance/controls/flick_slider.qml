import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 60 60", "wait 30", "move 66 60", "wait 30", "move 72 60", "wait 30", "move 78 60", "wait 30", "move 84 60", "wait 30", "move 90 60", "wait 30", "release 90 60", "wait 30"]
    Flickable {
        width: 200
        height: 200
        contentWidth: 200 * 2
        contentHeight: 200 * 1
        onMovingChanged: console.log("moving", moving)
        T.Slider {
            x: 20
            y: 40
            width: 160
            height: 40
            onPressedChanged: console.log("pressed is", pressed)
            onMoved: console.log("moved", value.toFixed(3))
            handle: Item {
                width: 20
                height: 20
            }
        }
    }
}
