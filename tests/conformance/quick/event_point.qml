import QtQuick
Window {
    visible: true; width: 200; height: 200
    property var input: ["press 30 30", "move 32 33", "release 32 33", "after 1000", "touch press 0 30 30", "wait 30", "touch move 0 33 31", "wait 30", "touch release 0 33 31", "wait 30"]
    function f(v) { return typeof v == "number" ? Math.round(v * 1000) / 1000 : v }
    function dump(n, p) {
        console.log(n, ["accepted", "id", "state", "rotation", "ellipseDiameters"].map(k => k + " " + f(p[k])).join(", "))
        console.log("  ", ["position", "pressPosition", "grabPosition", "scenePosition", "scenePressPosition", "sceneGrabPosition"].map(k => k + " " + p[k].x + "," + p[k].y).join(", "))
        console.log("  ", ["Position", "PressPosition", "LastPosition"].map(k => p["global" + k].x - p["scene" + k].x === p.globalPosition.x - p.scenePosition.x).join(" "), p.device.type, p.uniqueId.numericId, p.pressedButtons, p.modifiers, typeof p.velocity.x)
        if (p.device.type == PointerDevice.Mouse) console.log("  ", p.timestamp, p.pressTimestamp, p.lastTimestamp, f(p.timeHeld), p.lastPosition, p.sceneLastPosition)
    }
    Item {
        x: 10; y: 20; width: 100; height: 100
        TapHandler { onTapped: (p, b) => { console.log("button", b); dump("tapped", p) } onGrabChanged: (t, p) => dump("grab " + t, p) }
        TapHandler { gesturePolicy: TapHandler.WithinBounds; onSingleTapped: p => dump("single", p) }
    }
    Component.onCompleted: console.log(["Unknown", "Stationary", "Pressed", "Updated", "Released"].map(k => k + "=" + EventPoint[k]).join(" "))
}
