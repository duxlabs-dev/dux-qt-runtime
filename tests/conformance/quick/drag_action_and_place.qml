import QtQuick

// A drag that gets another place and another action in one turn moves once, and a new size alone doesn't move it.
Window {
    visible: true; width: 300; height: 100
    property var input: ["call start", "wait 30", "call both", "wait 30", "call wider", "wait 30", "call action", "wait 30", "call wider", "wait 30", "call drop"]
    function start() { console.log("start"); box.Drag.active = true }
    function both() { console.log("both"); box.Drag.proposedAction = Qt.CopyAction; box.x = 120 }
    function wider() { console.log("wider"); box.width += 10 }
    function action() { console.log("action"); box.Drag.proposedAction = Qt.LinkAction }
    function drop() { console.log("drop", box.Drag.drop()) }
    DropArea {
        x: 90; width: 100; height: 100
        onEntered: console.log("entered")
        onPositionChanged: d => console.log("position", d.x, d.proposedAction)
    }
    Item { id: box; x: 100; width: 20; height: 20 }
}
