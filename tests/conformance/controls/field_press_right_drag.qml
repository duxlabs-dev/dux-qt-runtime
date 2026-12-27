import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 10 right", "wait 20", "move 40 10", "wait 20", "move 60 10", "wait 20", "release 60 10 right", "wait 20"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        T.TextField {
            width: 100
            height: 40
            text: "hello wide world"
            onPressed: e => console.log("pressed", e.button, e.x, e.y, e.buttons, e.wasHeld, e.isClick)
            onReleased: e => console.log("released", e.button, e.x, e.isClick, e.wasHeld)
            onPressAndHold: e => console.log("held", e.button, e.x, e.wasHeld)
            onActiveFocusChanged: console.log("focus", activeFocus)
            onCursorPositionChanged: console.log("cursor", cursorPosition)
            onSelectedTextChanged: console.log("sel", selectedText)
        }
    }
}
