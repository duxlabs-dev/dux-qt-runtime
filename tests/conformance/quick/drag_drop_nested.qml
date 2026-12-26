import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["call next", "call next", "call next", "call next", "call next", "call off", "call next", "call drop", "call accept"]
    property var places: [50, 120, 130, 60, 170, 30]
    function next() { box.x = places.shift(); if (!box.Drag.active) box.Drag.active = true }
    function off() { inner.enabled = false }
    function drop() { console.log("drop", box.Drag.drop(), box.Drag.target?.objectName) }
    function accept() { box.x = 30; box.Drag.start(Qt.CopyAction | Qt.LinkAction); box.Drag.proposedAction = Qt.LinkAction; console.log(outer.drag.source === box, outer.drag.x, box.Drag.drop()) }
    component Drop: DropArea {
        onEntered: d => console.log(objectName, "entered", d.x, d.keys, d.formats, d.hasText, d.text, d.supportedActions, d.proposedAction)
        onExited: console.log(objectName, "exited")
        onPositionChanged: d => console.log(objectName, "position", d.x)
        onDropped: d => { console.log(objectName, "dropped", d.text, d.getDataAsString("a/b"), d.action); d.acceptProposedAction() }
        onContainsDragChanged: console.log(objectName, "contains", containsDrag)
    }
    Drop { id: outer; objectName: "outer"; width: 200; height: 100
        Drop { id: inner; objectName: "inner"; x: 100; width: 50; height: 50 } }
    Item { id: box; objectName: "box"; Drag.mimeData: ({ "text/plain": "hello", "a/b": "c" }) }
}
