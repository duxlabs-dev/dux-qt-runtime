import QtQuick

// An area that is enabled and disabled while the mouse rests on it. Qt takes until its next frame.
Window {
    visible: true
    width: 300; height: 200
    property bool on: false
    property var input: ["wait 200", "move 200 180", "move 50 50", "wait 200", "call turn", "wait 200", "call turn", "wait 200", "call turn", "wait 200", "move 52 50", "wait 200", "call turn", "wait 200", "call turn", "wait 200", "move 200 180", "wait 200"]
    function turn() { on = !on; console.log("on", on) }
    MouseArea { id: below; width: 100; height: 100; hoverEnabled: true; onContainsMouseChanged: console.log("below", containsMouse) }
    MouseArea { width: 100; height: 100; hoverEnabled: true; enabled: on; onContainsMouseChanged: console.log("area", containsMouse, mouseX) }
}
