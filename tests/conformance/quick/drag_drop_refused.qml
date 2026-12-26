import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["call next", "call next", "call next", "call next", "call drop"]
    property var places: [50, 120, 125, 130, 60]
    function next() { box.x = places.shift(); if (!box.Drag.active) box.Drag.active = true }
    function drop() { console.log("drop", box.Drag.drop(), box.Drag.target?.objectName) }
    component Drop: DropArea {
        onEntered: d => { console.log(objectName, "entered", d.x, d.keys, d.formats, d.hasText, d.text, d.supportedActions); if (objectName === "inner") d.accepted = false }
        onExited: console.log(objectName, "exited")
        onPositionChanged: d => console.log(objectName, "position", d.x)
        onDropped: d => { console.log(objectName, "dropped", d.text, d.getDataAsString("a/b"), d.action); d.acceptProposedAction() }
        onContainsDragChanged: console.log(objectName, "contains", containsDrag)
    }
    Drop { id: outer; objectName: "outer"; width: 200; height: 100
        Drop { id: inner; objectName: "inner"; x: 100; width: 50; height: 50 } }
    Item { id: box; objectName: "box"; Drag.mimeData: ({ "text/plain": "hello", "a/b": "c" }) }
}
