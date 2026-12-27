import QtQuick

Window {
    visible: true
    width: 200
    height: 200

    property var input: ["move 10 10", "wait 30", "move 150 150", "wait 30"]

    MouseArea {
        width: 50
        height: 50
        hoverEnabled: true
        onHoveredChanged: console.log("hovered", containsMouse)
        onEntered: console.log("entered")
        onExited: console.log("exited")
    }
}
