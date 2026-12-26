import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: [].concat(["call click"], Script.mouse("left", ["40 20"]), ["call across"], Script.mouse("left", Script.line(40, 20, 120, 24)), ["call down"], Script.mouse("left", Script.line(40, 100, 44, 40)), ["call click"], Script.mouse("left", ["40 20"]))
    function across() {
        console.log("-- across");
    }
    function down() {
        console.log("-- down");
    }
    function click() {
        console.log("-- click");
    }
    ListView {
        anchors.fill: parent
        model: 12
        onDraggingChanged: console.log("list dragging", dragging)
        delegate: Item {
            id: row
            required property int index
            width: 300
            height: 60
            MouseArea {
                anchors.fill: parent
                onPressed: console.log(row.index, "pressed")
                onClicked: console.log(row.index, "clicked")
                onCanceled: console.log(row.index, "canceled")
            }
            MouseArea {
                x: 200
                width: 100
                height: 60
                onPressed: console.log(row.index, "button pressed")
                onClicked: console.log(row.index, "button clicked")
                onCanceled: console.log(row.index, "button canceled")
            }
            DragHandler {
                target: null
                yAxis.enabled: false
                grabPermissions: PointerHandler.CanTakeOverFromItems | PointerHandler.CanTakeOverFromHandlersOfDifferentType
                onActiveChanged: console.log(row.index, "swipe", active)
                onGrabChanged: t => console.log(row.index, "grab", t)
            }
        }
    }
}
