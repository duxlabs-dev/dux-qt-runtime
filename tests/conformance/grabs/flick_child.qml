import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 100", "move 20 80", "move 20 60", "move 20 40", "release", "wait 30"]
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        onDraggingChanged: console.log("dragging", dragging)
        Item {
            width: 200
            height: 900
            LoggedTap {
                objectName: "tap"
            }
        }
    }
}
