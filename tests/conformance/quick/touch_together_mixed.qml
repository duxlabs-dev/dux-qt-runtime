import QtQuick
Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 20 20", "wait 30", "touch move 0 40 40 press 1 80 20", "wait 30", "touch release 0 40 40 move 1 90 30", "wait 30", "touch press 0 20 20 move 1 90 60", "wait 30", "touch release 0 20 20 release 1 90 60", "wait 30"]
    function l(a) { return a.map(p => p.pointId + ":" + p.x + "," + p.y).join(" ") }
    MultiPointTouchArea {
        anchors.fill: parent
        onPressed: p => console.log("pressed", l(p)); onUpdated: p => console.log("updated", l(p)); onReleased: p => console.log("released", l(p)); onTouchUpdated: p => console.log("touchUpdated", l(p))
    }
}
