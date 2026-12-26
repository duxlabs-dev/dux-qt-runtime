import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 50 80", "after 40", "move 50 75", "after 40", "move 50 60", "after 40", "move 50 50", "after 40", "move 50 45", "after 200", "move 50 44", "after 200", "release", "wait 100", "call report"]
    function report() { console.log(f.contentX, f.contentY, f.moving, f.dragging, f.flicking) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onContentYChanged: console.log("y", contentY)
        onMovementStarted: console.log("movementStarted", moving, dragging, flicking)
        onMovementEnded: console.log("movementEnded", moving, dragging, flicking)
        onDragStarted: console.log("dragStarted", dragging)
        onDragEnded: console.log("dragEnded", dragging)
        onFlickStarted: console.log("flickStarted")
        onFlickEnded: console.log("flickEnded")
        onMovingChanged: console.log("moving", moving, movingHorizontally, movingVertically)
        onDraggingChanged: console.log("dragging", dragging, draggingVertically)
        onMovingVerticallyChanged: console.log("movingVertically", movingVertically)
        onDraggingVerticallyChanged: console.log("draggingVertically", draggingVertically)
    }
}
