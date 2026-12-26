import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 10 10", "move 30 10", "move 50 10", "release", "press 110 10", "move 130 10", "move 150 10", "release", "press 210 10", "move 230 10", "move 250 10", "release"]
    component Area: MouseArea { onPressed: console.log(objectName, "pressed"); onReleased: console.log(objectName, "released"); onCanceled: console.log(objectName, "canceled"); onClicked: console.log(objectName, "clicked") }
    component Dragger: DragHandler { target: null; onActiveChanged: console.log(objectName, "drag", active) }
    Item { width: 100; height: 100; Dragger { objectName: "parent" } Area { objectName: "area"; anchors.fill: parent } }
    Item { x: 100; width: 100; height: 100; Dragger { objectName: "polite"; grabPermissions: PointerHandler.TakeOverForbidden } Area { objectName: "kept"; anchors.fill: parent } }
    Item { x: 200; width: 100; height: 100; Dragger { objectName: "blocked" } Area { objectName: "stubborn"; anchors.fill: parent; preventStealing: true } }
}
