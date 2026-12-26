import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "release", "press 20 20", "release", "wait 30"]
    LoggedArea {
        objectName: "back"
        onDoubleClicked: console.log("double")
    }
    Item {
        anchors.fill: parent
        LoggedTap {
            objectName: "tap"
            onDoubleTapped: console.log("double tapped")
        }
    }
}
