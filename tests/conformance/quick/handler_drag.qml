import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "move 18 10", "move 25 14", "move 40 30", "release", "press 50 50", "move 30 90", "release", "press 110 110", "move 150 110", "move 190 180", "release"]
    Rectangle {
        id: box; width: 60; height: 60
        onXChanged: console.log("x", x, y)
        onYChanged: console.log("y", x, y)
        DragHandler {
            id: d
            onActiveChanged: console.log("active", active, translation, persistentTranslation, centroid.position, centroid.scenePressPosition)
            onTranslationChanged: delta => console.log("translation", activeTranslation, persistentTranslation, delta)
            onGrabChanged: (t, p) => console.log("grab", t)
            onCanceled: console.log("canceled")
        }
    }
    Rectangle {
        id: rail; x: 100; y: 100; width: 50; height: 50
        onXChanged: console.log("rail x", x)
        onYChanged: console.log("rail y", y)
        DragHandler { yAxis.enabled: false; xAxis.minimum: 90; xAxis.maximum: 120; onActiveChanged: console.log("rail", active, xAxis.activeValue) }
    }
}
