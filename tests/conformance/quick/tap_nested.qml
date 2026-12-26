import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["click 10 10", "after 600", "click 60 10", "after 600", "click 110 10", "after 600", "click 160 10", "after 600", "click 10 110", "after 600", "press 210 10", "move 240 10", "move 260 10", "release"]
    component Tap: TapHandler { onTapped: console.log(objectName, "tapped"); onPressedChanged: console.log(objectName, "pressed", pressed); onCanceled: console.log(objectName, "canceled") }
    component Area: MouseArea { width: 50; height: 50; onPressed: console.log(objectName, "area pressed"); onReleased: console.log(objectName, "area released"); onClicked: console.log(objectName, "area clicked"); onCanceled: console.log(objectName, "area canceled") }
    Item {
        width: 200; height: 100
        Tap { objectName: "outer" }
        Area { objectName: "over" }
        Item { x: 50; width: 50; height: 50; Tap { objectName: "inner" } }
        Item { x: 100; width: 50; height: 50; Tap { objectName: "exclusive"; gesturePolicy: TapHandler.ReleaseWithinBounds } }
    }
    Area { objectName: "with handler"; y: 100
        Tap { objectName: "in area" } }
    Item { x: 200; width: 100; height: 100
        Tap { objectName: "dragged" }
        DragHandler { target: null; onActiveChanged: console.log("drag", active) } }
}
