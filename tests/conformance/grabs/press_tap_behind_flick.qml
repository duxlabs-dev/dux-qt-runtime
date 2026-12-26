import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "wait 30", "release", "wait 30"]
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        LoggedArea {
            objectName: "in"
        }
        Item {
            anchors.fill: parent
            LoggedTap {
                objectName: "tap"
            }
        }
    }
}
