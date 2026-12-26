import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 50 90", "move 50 80", "move 50 65", "move 50 50", "move 50 35", "release", "call report", "wait 2500", "call end"]
    function report() { console.log(f.moving, f.dragging, f.flicking, f.flickingVertically, f.verticalVelocity > 100) }
    function end() { console.log(f.contentY > 100, f.contentY < 900, f.contentY === Math.round(f.contentY), f.moving, f.flicking, f.verticalVelocity) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 3000
        onMovementStarted: console.log("movementStarted")
        onMovementEnded: console.log("movementEnded", moving, flicking)
        onDragStarted: console.log("dragStarted")
        onDragEnded: console.log("dragEnded")
        onFlickStarted: console.log("flickStarted", flicking, moving, dragging)
        onFlickEnded: console.log("flickEnded", flicking, moving)
        onFlickingChanged: console.log("flicking", flicking)
    }
}
