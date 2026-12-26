import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 10 10", "touch press 1 110 10", "touch move 0 20 20", "touch release 1 110 10", "touch release 0 20 20"]
    component Tap: TapHandler { onPressedChanged: console.log(objectName, "pressed", pressed, point.position); onTapped: p => console.log(objectName, "tapped", p.position); onCanceled: console.log(objectName, "canceled") }
    Item { width: 100; height: 100; Tap { objectName: "left"; gesturePolicy: TapHandler.WithinBounds } }
    Item { x: 100; width: 100; height: 100; Tap { objectName: "right" } }
}
