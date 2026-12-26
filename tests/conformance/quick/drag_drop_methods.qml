import QtQuick

Window {
    id: win
    visible: true; width: 300; height: 200
    property var input: ["call one", "call two", "call three"]
    function one() { box.Drag.start(); box.x = 110; box.x = 115; console.log("cancel"); box.Drag.cancel(); console.log(box.Drag.active, box.Drag.target) }
    function two() { box.x = 0; box.Drag.active = true; box.x = 120; area.accept = false; box.x = 0; box.x = 120; console.log(box.Drag.target, box.Drag.drop(), box.Drag.active) }
    function three() { area.accept = true; box.x = 0; box.Drag.start(Qt.CopyAction); box.x = 120; area.enabled = false; box.x = 121; console.log(box.Drag.target); area.enabled = true; box.x = 122; box.Drag.active = false; console.log(area.containsDrag) }
    DropArea {
        id: area; objectName: "area"; property bool accept: true
        x: 100; width: 80; height: 80
        onEntered: d => { console.log("entered", d.x, d.supportedActions, d.proposedAction, d.keys.length, d.hasText); d.accepted = accept }
        onExited: console.log("exited")
        onPositionChanged: d => console.log("position", d.x)
        onDropped: d => console.log("dropped", d.x, d.action, d.proposedAction)
    }
    Item { id: box; width: 10; height: 10; Component.onCompleted: console.log(Drag.supportedActions, Drag.proposedAction, Drag.dragType, Drag.hotSpot, Drag.keys, Drag.source === box, Drag.target, Drag.active) }
}
