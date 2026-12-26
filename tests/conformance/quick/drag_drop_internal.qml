import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 10 10", "move 30 10", "move 60 10", "move 120 20", "move 130 20", "move 220 20", "move 130 30", "release", "call report", "press 135 35", "move 160 35", "move 230 35", "release", "call report"]
    function report() { console.log("target", box.Drag.target?.objectName, box.x, box.y, box.Drag.active) }
    component Drop: DropArea {
        width: 80; height: 80
        onEntered: d => console.log(objectName, "entered", d.x, d.y, d.keys, d.source === box, d.accepted, d.proposedAction, d.supportedActions, containsDrag, drag.source === box)
        onExited: console.log(objectName, "exited", containsDrag, drag.source)
        onPositionChanged: d => console.log(objectName, "position", d.x, d.y, drag.x, drag.y)
        onDropped: d => { console.log(objectName, "dropped", d.x, d.y, d.action, d.accepted, containsDrag); d.accept(Qt.CopyAction) }
        onContainsDragChanged: console.log(objectName, "contains", containsDrag)
    }
    Drop { objectName: "one"; x: 100; keys: ["a", "b"] }
    Drop { objectName: "two"; x: 200; keys: ["c"] }
    Rectangle {
        id: box; objectName: "box"; width: 40; height: 40
        Drag.active: area.drag.active; Drag.keys: ["b"]; Drag.hotSpot.x: 5; Drag.hotSpot.y: 6
        Drag.onDragStarted: console.log("started"); Drag.onDragFinished: a => console.log("finished", a)
        Drag.onActiveChanged: console.log("active", Drag.active)
        Drag.onTargetChanged: console.log("target", Drag.target?.objectName)
        MouseArea { id: area; anchors.fill: parent; drag.target: box; onReleased: console.log("drop", box.Drag.drop()) }
    }
}
