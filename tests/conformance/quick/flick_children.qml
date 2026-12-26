import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 50 50", "release", "press 50 50", "move 50 45", "release", "press 50 50", "after 100", "move 50 30", "after 100", "move 50 20", "after 100", "move 50 10", "after 300", "release", "wait 50", "press 150 50", "after 100", "move 150 30", "after 100", "move 150 20", "after 300", "release", "call report"]
    function report() { console.log(f.contentY, g.contentY) }
    component Area: MouseArea { anchors.fill: parent; onPressed: m => console.log(objectName, "pressed", m.y); onReleased: console.log(objectName, "released"); onClicked: console.log(objectName, "clicked"); onCanceled: console.log(objectName, "canceled") }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onDraggingChanged: console.log("f dragging", dragging)
        Area { objectName: "f" }
    }
    Flickable {
        id: g; x: 100; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onDraggingChanged: console.log("g dragging", dragging)
        Area { objectName: "g"; preventStealing: true }
    }
}
