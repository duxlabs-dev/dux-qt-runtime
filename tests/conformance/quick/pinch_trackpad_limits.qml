import QtQuick
import "pinch_scripts/Handler.js" as Log

Window {
    visible: true; width: 400; height: 400
    property var input: ["pinch begin 100 60", "call r", "pinch update 100 60 1.1", "call r", "pinch update 110 60 1.2", "call r", "pinch update 110 60 1 -30", "call r", "pinch end 110 60", "call r", "pinch begin 50 50", "pinch update 50 50 0.5", "call r", "pinch end 50 50", "call r"]
    function r() { Log.report() }
    Item {
        x: 20; y: 10
        Rectangle {
            id: b; x: 10; width: 200; height: 200
            PinchHandler {
                id: p; maximumScale: 1.2; minimumRotation: -3; persistentScale: 1.1
                onActiveChanged: console.log("active", active, active ? Log.q(centroid.position) + " " + Log.q(centroid.scenePressPosition) : "", Log.f(activeScale), Log.q(activeTranslation))
                onUpdated: console.log("updated", Log.f(b.scale))
                onScaleChanged: d => console.log("scale", Log.f(d), Log.f(b.scale)); onRotationChanged: d => console.log("rotation", Log.f(d)); onTranslationChanged: d => console.log("translation", Log.q(d), Log.f(b.x))
            }
        }
    }
}
