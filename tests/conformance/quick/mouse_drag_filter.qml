import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 20 20", "move 30 20", "move 40 20", "move 60 20", "release", "press 40 20", "release"]
    MouseArea {
        id: outer; width: 200; height: 100
        drag.target: box; drag.filterChildren: true
        onPressed: console.log("outer pressed")
        onReleased: console.log("outer released")
        onClicked: console.log("outer clicked")
        onCanceled: console.log("outer canceled")
        Item {
            id: box; width: 100; height: 50
            onXChanged: console.log("x", x)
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
