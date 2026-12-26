import QtQuick
Window {
    visible: true; width: 400; height: 200
    property var input: ["touch press 0 20 20 press 1 80 20", "wait 30", "call s", "touch move 0 30 40 move 1 90 40", "wait 30", "call s", "touch move 0 60 90 move 1 95 90", "wait 30", "touch release 0 60 90 release 1 95 90", "wait 30",
      "touch press 0 220 20 press 1 280 20", "wait 30", "touch move 0 215 30 move 1 290 30", "wait 30", "touch move 0 205 40 move 1 310 40","wait 30", "touch move 0 200 40 release 1 310 40","wait 30","touch release 0 200 40", "wait 30"]
    function s() { console.log("step") }
    function l(a) { return a.map(p => p.pointId + ":" + p.x + "," + p.y).join(" ") }
    MultiPointTouchArea {
        width: 200; height: 200
        onPressed: p => console.log("pressed", l(p)); onUpdated: p => console.log("updated", l(p)); onReleased: p => console.log("released", l(p)); onTouchUpdated: p => console.log("touchUpdated", l(p)); onGestureStarted: g => console.log("gesture", l(g.touchPoints))
    }
    Item {
        x: 200; width: 200; height: 200
        PinchHandler { id: p; target: null; onActiveChanged: console.log("active", active); onUpdated: console.log("pinch", activeScale.toFixed(3), activeRotation.toFixed(1), activeTranslation)
            onCentroidChanged: console.log("centroid", centroid.position) }
        TapHandler { onPressedChanged: console.log("tap", pressed); onGrabChanged: (t, p) => console.log("tapgrab", t, p.id >= 0) }
    }
}
