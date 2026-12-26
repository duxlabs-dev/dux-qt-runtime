import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["touch press 0 20 20", "wait 30", "touch move 0 20 50", "wait 30", "touch move 0 20 70", "wait 30", "touch release 0 20 70", "wait 30"]
    LoggedArea {
        objectName: "back"
    }
    Item {
        anchors.fill: parent
        LoggedDrag {
            objectName: "drag"
        }
    }
}
