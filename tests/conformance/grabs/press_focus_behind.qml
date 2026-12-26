import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "wait 30", "release", "wait 30"]
    FocusScope {
        anchors.fill: parent
        TextInput {
            id: t
            width: 100
            height: 40
            onActiveFocusChanged: console.log("focus", activeFocus)
        }
    }
    Item {
        anchors.fill: parent
        LoggedTap {
            objectName: "tap"
        }
    }
}
