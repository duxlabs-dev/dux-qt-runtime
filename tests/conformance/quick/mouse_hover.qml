import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 10 10", "move 20 20", "press", "move 150 20", "move 160 20", "release", "move 30 30", "leave", "move 40 40"]
    MouseArea {
        width: 100; height: 100; hoverEnabled: true
        onPressed: m => console.log("pressed", containsMouse)
        onReleased: m => console.log("released", containsMouse)
        onClicked: m => console.log("clicked")
        onPositionChanged: m => console.log("position", m.x, m.y, m.buttons)
        onEntered: console.log("entered", containsMouse, mouseX, mouseY)
        onExited: console.log("exited", containsMouse, mouseX, mouseY)
        onContainsMouseChanged: console.log("containsMouse", containsMouse)
    }
}
