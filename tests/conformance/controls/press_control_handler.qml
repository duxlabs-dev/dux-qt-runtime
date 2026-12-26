import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    Component.onCompleted: console.log("nothing gets through")
    width: 200
    height: 200
    property var input: ["press 20 20", "wait 30", "release 20 20", "wait 600", "press 20 20 right", "wait 30", "release 20 20 right", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.Control {
            width: 100
            height: 40
            HoverHandler {}
        }
    }
}
