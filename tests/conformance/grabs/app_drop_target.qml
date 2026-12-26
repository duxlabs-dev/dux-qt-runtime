import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call drag"].concat(Script.both(Script.line(20, 20, 160, 100)), ["call click"], Script.both(["20 20"]))
    function drag() {
        console.log("-- drag");
    }
    function click() {
        box.x = 0;
        box.y = 0;
        console.log("-- click");
    }
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        onDraggingChanged: console.log("page dragging", dragging)
        DropArea {
            x: 100
            y: 60
            width: 100
            height: 100
            onEntered: d => console.log("entered", d.source.objectName)
            onExited: console.log("exited")
            onDropped: d => console.log("dropped", d.x, d.y)
        }
        Rectangle {
            id: box
            objectName: "box"
            width: 40
            height: 40
            Drag.active: area.drag.active
            Drag.hotSpot.x: 20
            Drag.hotSpot.y: 20
            Drag.onActiveChanged: console.log("Drag.active", Drag.active)
            MouseArea {
                id: area
                anchors.fill: parent
                drag.target: parent
                onPressed: console.log("pressed")
                onReleased: {
                    console.log("released", drag.active, parent.x, parent.y);
                    parent.Drag.drop();
                }
                onClicked: console.log("clicked")
                onCanceled: console.log("canceled")
            }
        }
    }
}
