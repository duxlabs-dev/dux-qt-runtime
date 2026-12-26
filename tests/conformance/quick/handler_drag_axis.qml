import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "move 10 40", "move 10 60", "release", "press 110 10", "move 112 10", "move 116 12", "release"]
    Item { width: 100; height: 100
        DragHandler { objectName: "x"; target: null; yAxis.enabled: false; onActiveChanged: console.log(objectName, active, activeTranslation) }
        DragHandler { objectName: "y"; target: null; xAxis.enabled: false; onActiveChanged: console.log(objectName, active, activeTranslation) } }
    Item { x: 100; width: 100; height: 100
        DragHandler { target: null; dragThreshold: 1; onActiveChanged: console.log("small", active, activeTranslation); onActiveTranslationChanged: console.log(activeTranslation) } }
    Component.onCompleted: { const h = contentItem.children[0].resources[0]; console.log(h.xAxis.minimum < -1e300, h.xAxis.maximum > 1e300, h.xAxis.enabled, h.snapMode, h.minimumPointCount, h.maximumPointCount) }
}
