import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 10 10", "press 10 10", "release", "move 150 10", "press 150 10", "release", "press 20 20", "move 150 50", "move 30 20", "release"]
    MouseArea {
        id: area
        width: 100; height: 100
        function log(what, m) { console.log(what, m.x, m.y, m.button, m.buttons, m.modifiers, m.isClick, m.wasHeld, m.accepted, pressed, containsMouse, containsPress, pressedButtons) }
        onPressed: m => log("pressed", m)
        onReleased: m => log("released", m)
        onClicked: m => log("clicked", m)
        onPositionChanged: m => log("position", m)
        onEntered: console.log("entered", pressed, mouseX, mouseY)
        onExited: console.log("exited", pressed, mouseX, mouseY)
        onCanceled: console.log("canceled")
        onPressedChanged: console.log("pressedChanged", pressed, containsMouse)
        onContainsMouseChanged: console.log("containsMouse", containsMouse)
        onContainsPressChanged: console.log("containsPress", containsPress)
        onPressedButtonsChanged: console.log("buttons", pressedButtons)
        onMouseXChanged: console.log("mouseX", mouseX)
    }
}
