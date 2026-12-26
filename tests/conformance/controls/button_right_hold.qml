import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20 right", "wait 30", "move 24 24", "wait 1000", "release 24 24 right", "wait 30"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.Button {
            focusPolicy: Qt.StrongFocus
            width: 100
            height: 40
            onPressedChanged: console.log("pressed is", pressed)
            onPressed: console.log("pressed")
            onReleased: console.log("released")
            onClicked: console.log("clicked")
            onCanceled: console.log("canceled")
            onToggled: console.log("toggled", checked)
            onPressAndHold: console.log("held")
            HoverHandler {}
        }
    }
}
