import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 50 20", "after 100", "move 50 40", "after 100", "move 50 50", "after 100", "move 50 70", "after 300", "move 50 71", "after 300", "release", "wait 600", "call report", "press 150 20", "after 100", "move 150 40", "after 100", "move 150 50", "after 100", "move 150 70", "after 300", "release", "wait 100", "call report"]
    function report() { console.log(f.contentY, g.contentY, f.moving, g.moving) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onDraggingChanged: console.log("f", dragging, contentY, verticalOvershoot)
        onMovementEnded: console.log("f ended", contentY)
        onAtYBeginningChanged: console.log("beginning", atYBeginning)
    }
    Flickable {
        id: g; x: 100; width: 100; height: 100; contentWidth: 100; contentHeight: 1000; boundsBehavior: Flickable.StopAtBounds
        onDraggingChanged: console.log("g", dragging, contentY)
        onMovingChanged: console.log("g moving", moving)
    }
}
