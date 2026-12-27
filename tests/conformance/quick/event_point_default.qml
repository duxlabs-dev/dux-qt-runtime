import QtQuick

QtObject {
    property eventPoint p
    property eventPoint q
    property var v
    Component.onCompleted: {
        console.log(typeof p, typeof q, p == null);
        console.log(p.uniqueId.numericId);
        for (const k of ["id", "device", "position", "pressPosition", "grabPosition", "scenePosition",
            "scenePressPosition", "sceneGrabPosition", "globalPosition", "globalPressPosition", "globalGrabPosition",
            "velocity", "state", "ellipseDiameters", "pressure", "rotation", "timeHeld", "accepted", "timestamp",
            "pressTimestamp", "lastTimestamp"]) {
            let s = "";
            try { s = String(p[k]); } catch (e) { s = "threw " + e; }
            console.log(k, typeof p[k], s);
        }
        try { p = undefined; } catch (e) { console.log("no undefined"); }
        v = p;
        console.log(v.id);
        Qt.quit();
    }
}
