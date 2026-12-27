import QtQuick

// An area under a resting mouse that is enabled, and moves with its parent before or after that.
Window {
    id: window
    width: 300; height: 200; visible: true
    property var input: ["wait 50", "move 200 180", "move 100 100", "wait 200", "call show",
        "call enable", "wait 200", "call show", "call shift", "wait 200", "call show", "call grow", "wait 200", "call show", "move 101 100", "wait 200", "call show",
        "call disable", "wait 200", "call show", "call shift", "wait 200", "call show", "call enable", "wait 200", "call show", "call shift", "wait 200", "call show", "move 100 100", "wait 200", "call show",
        "call both", "wait 200", "call show", "move 101 100", "wait 200", "call show"]
    property bool on: false
    function enable() { on = true }
    function disable() { on = false }
    function shift() { tile.x += 7 }
    function grow() { tile.width += 10 }
    function both() { on = false; tile.x += 3; on = true; tile.y += 3 }
    function show() { console.log("on", on, "contains", area.containsMouse, area.mouseX, area.mouseY) }

    Rectangle { x: 280; width: 10; height: 10; color: "red"; RotationAnimation on rotation { running: true; loops: Animation.Infinite; from: 0; to: 360; duration: 700 } }
    Rectangle {
        id: tile
        x: 20; y: 20; width: 150; height: 150
        color: area.containsMouse ? "red" : "steelblue"
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            enabled: window.on
            onEntered: console.log("entered")
            onExited: console.log("exited")
        }
    }
}
