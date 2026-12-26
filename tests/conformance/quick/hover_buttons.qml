import QtQuick

// A mouse area that doesn't have the press hears of moves as of ones without buttons.
Window {
    width: 200; height: 200; visible: true
    MouseArea {
        anchors.fill: parent; hoverEnabled: true; acceptedButtons: Qt.RightButton
        onPositionChanged: e => console.log("move", e.x, e.y, e.button, e.buttons, pressed, containsMouse)
        onPressed: e => console.log("pressed", e.buttons)
        onReleased: e => console.log("released", e.buttons)
        onEntered: console.log("entered", mouseX, mouseY)
        onExited: console.log("exited")
        onPressedButtonsChanged: console.log("buttons", pressedButtons)
    }
    property list<string> input: ["move 20 20", "press 20 20", "move 30 30", "move 40 40", "release 40 40", "move 50 50",
        "press 50 50 right", "move 60 60", "press 60 60", "move 70 70", "release 70 70 right", "move 80 80", "release 80 80", "move 90 90"]
}
