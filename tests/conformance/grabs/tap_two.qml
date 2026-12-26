import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "wait 30", "release", "wait 30"]
    LoggedArea {
        objectName: "back"
    }
    Item {
        anchors.fill: parent
        LoggedTap {
            objectName: "low"
        }
    }
    Item {
        anchors.fill: parent
        LoggedTap {
            objectName: "top"
        }
    }
}
