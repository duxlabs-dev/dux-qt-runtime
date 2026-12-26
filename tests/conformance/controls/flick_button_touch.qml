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
        T.Button {
            x: 20
            y: 20
            width: 160
            height: 160
            onPressedChanged: console.log("pressed is", pressed)
            onCanceled: console.log("canceled")
            onClicked: console.log("clicked")
        }
    }
}
