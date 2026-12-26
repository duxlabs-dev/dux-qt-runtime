import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 10 10", "wait 30", "touch move 0 15 10", "wait 30", "touch move 0 30 10", "wait 30", "touch move 0 40 10", "wait 30", "touch press 1 60 60", "wait 30", "touch move 1 60 90", "wait 30", "touch release 0 40 10", "wait 30", "touch release 1 60 90", "wait 30",
        "touch press 0 10 10", "wait 30", "call take", "touch move 0 50 10", "wait 30", "touch move 0 60 10", "wait 30", "touch press 1 60 60", "wait 30", "touch move 1 60 90", "wait 30", "touch release 1 60 90", "wait 30", "touch release 0 60 10", "wait 30",
        "touch press 0 10 10", "wait 30", "touch move 0 50 10", "wait 30", "touch release 0 50 10"]
    property bool taken
    function take() { taken = true }
    MultiPointTouchArea {
        anchors.fill: parent
        onGestureStarted: g => { console.log("gesture", g.touchPoints.map(p => p.x + " " + p.pressed)); if (taken) { g.grab(); taken = false } }
        onPressed: p => console.log("pressed", p.map(p => p.pointId + " " + p.x), touchPoints.length)
        onUpdated: p => console.log("updated", p.map(p => p.pointId + " " + p.x))
        onReleased: p => console.log("released", p.map(p => p.pointId))
    }
}
