import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20 right", "wait 30", "release 20 20 right", "wait 30", "press 20 20", "wait 30", "release", "wait 30"]
    LoggedArea {
        objectName: "back"
        acceptedButtons: Qt.LeftButton | Qt.RightButton
    }
    Item {
        anchors.fill: parent
        LoggedTap {
            objectName: "tap"
            acceptedButtons: Qt.RightButton
        }
    }
}
