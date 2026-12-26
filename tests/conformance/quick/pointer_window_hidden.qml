import QtQuick

// A window that was hidden doesn't know where the pointer rests when it is shown again.
Window {
    id: win
    visible: true
    width: 200; height: 200
    property var input: ["move 50 50", "call away", "wait 100", "call back", "wait 100", "call shift", "wait 100", "move 60 50", "press 50 150", "wait 100", "release 50 150", "call back", "wait 100", "move 52 150", "move 50 60", "click 50 60"]
    function away() { console.log("away"); win.visible = false }
    function back() { console.log("back"); win.visible = true }
    function shift() { console.log("shift"); box.x = 10 }
    MouseArea { id: door; y: 120; width: 200; height: 80; hoverEnabled: true; onPressed: { console.log("door"); win.visible = false } onReleased: console.log("door released"); onCanceled: console.log("door canceled"); onContainsMouseChanged: console.log("door has", containsMouse); onPressedChanged: console.log("door pressed", pressed) }
    Rectangle {
        id: box
        width: 100; height: 100
        HoverHandler { onHoveredChanged: console.log("handler", hovered) }
        MouseArea { anchors.fill: parent; hoverEnabled: true; onEntered: console.log("entered"); onExited: console.log("exited"); onClicked: console.log("clicked") }
    }
}
