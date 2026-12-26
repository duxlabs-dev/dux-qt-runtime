import QtQuick

// A finger drags a MouseArea's target from an area inside it.
Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 20 20", "wait 30", "touch move 0 30 20", "wait 30", "touch move 0 45 20", "wait 30", "touch move 0 60 20", "wait 30", "touch move 0 80 20", "wait 30", "call told", "touch release 0 80 20", "wait 30", "call told"]
    function told() { console.log(box.x > 20, outer.drag.active, outer.pressed) }
    MouseArea {
        id: outer; width: 200; height: 100
        drag.target: box; drag.filterChildren: true
        onReleased: console.log("outer released")
        onClicked: console.log("outer clicked")
        onCanceled: console.log("outer canceled")
        Item {
            id: box; width: 100; height: 50
            MouseArea {
                anchors.fill: parent
                onPressed: console.log("inner pressed")
                onReleased: console.log("inner released")
                onClicked: console.log("inner clicked")
                onCanceled: console.log("inner canceled")
            }
        }
    }
}
