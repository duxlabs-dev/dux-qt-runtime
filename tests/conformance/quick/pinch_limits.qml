import QtQuick
import "pinch_scripts/Handler.js" as Log

Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 80 100", "wait 30", "touch press 1 120 100", "wait 30", "touch move 0 60 100", "wait 30", "call r", "touch move 1 160 120", "wait 30", "call r", "touch move 1 200 120", "wait 30", "call r", "touch release 0 0 0", "wait 30", "touch release 1 0 0", "wait 30", "call r", "touch press 0 80 100", "wait 30", "touch press 1 120 100", "wait 30", "touch move 1 140 100", "wait 30", "call r", "touch move 1 100 100", "wait 30", "call r", "touch move 1 90 100", "wait 30", "call r", "touch move 1 84 100", "wait 30", "call r", "touch move 1 84 140", "wait 30", "call r", "touch release 0 0 0", "wait 30", "touch release 1 0 0", "wait 30", "call r"]
    function r() { Log.report() }
    Item {
        x: 20; y: 10
        Rectangle {
            id: b; x: 10; width: 200; height: 200
            PinchHandler {
                id: p; minimumScale: 0.5; maximumScale: 2; minimumRotation: -5; maximumRotation: 10; xAxis.maximum: 20; yAxis.minimum: 5
                onActiveChanged: console.log("active", active, active ? Log.q(centroid.position) + " " + Log.q(centroid.scenePressPosition) : "", Log.f(activeScale), Log.q(activeTranslation))
                onUpdated: console.log("updated", Log.f(b.scale))
                onScaleChanged: d => console.log("scale", Log.f(d), Log.f(b.scale)); onRotationChanged: d => console.log("rotation", Log.f(d)); onTranslationChanged: d => console.log("translation", Log.q(d), Log.f(b.x))
            }
        }
    }
}
