import QtQuick
Window {
    visible: true; width: 400; height: 200
    property var input: ["touch press 0 20 20 press 1 60 20", "wait 30", "touch move 0 21 21 move 1 61 21", "wait 30", "touch release 0 21 21 press 2 40 80", "wait 30", "touch release 1 61 21 move 2 45 85", "wait 30", "touch release 2 45 85", "wait 30"]
    function l(a) { return a.map(p => p.pointId + ":" + p.x + "," + p.y).join(" ") }
    Item {
        width: 100; height: 200
        TapHandler { onPressedChanged: console.log("tap1", pressed); onTapped: p => console.log("tapped", p.position) }
        MultiPointTouchArea {
            anchors.fill: parent; minimumTouchPoints: 2; maximumTouchPoints: 2
            onPressed: p => console.log("pressed", l(p)); onUpdated: p => console.log("updated", l(p)); onReleased: p => console.log("released", l(p)); onTouchUpdated: p => console.log("touchUpdated", l(p)); onCanceled: p => console.log("canceled", l(p))
        }
    }
}
