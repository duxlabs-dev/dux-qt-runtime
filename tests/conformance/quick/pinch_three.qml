import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 80 100", "wait 30", "touch press 1 120 100", "wait 30", "touch press 2 100 140", "wait 30", "touch move 0 60 100", "wait 30", "touch move 1 140 120", "wait 30", "touch move 2 100 180", "wait 30"]
    function q(p) { return p.x.toFixed(2) + "," + p.y.toFixed(2) }
    Item {
        anchors.fill: parent
        PinchHandler {
            minimumPointCount: 3; maximumPointCount: 3; target: null
            onActiveChanged: console.log("active", active)
            onScaleChanged: console.log("scale", activeScale.toFixed(3))
            onRotationChanged: console.log("rotation", activeRotation.toFixed(3))
            onTranslationChanged: console.log("translation", q(activeTranslation), q(centroid.position))
        }
    }
}
