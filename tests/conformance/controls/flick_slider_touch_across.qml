import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 1 60 60", "wait 30", "touch move 1 60 66", "wait 30", "touch move 1 60 72", "wait 30", "touch move 1 60 78", "wait 30", "touch move 1 60 84", "wait 30", "touch move 1 60 90", "wait 30", "touch release 1 60 90", "wait 30"]
    Flickable {
        width: 200
        height: 200
        contentWidth: 200 * 1
        contentHeight: 200 * 2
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
