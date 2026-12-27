import QtQuick
import QtQuick.Templates as T

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 60 30", "wait 20", "move 60 20", "wait 20", "move 60 5", "wait 20", "move 60 -20", "wait 20", "release 60 -20", "wait 20"]
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            onPressed: m => console.log("behind", m.button)
        }
        Flickable {
            width: 100
            height: 100
            contentHeight: 600
            onMovingChanged: console.log('moving', moving)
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
}
