import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "move 15 10", "move 21 10", "move 40 30", "move 100 300", "move 60 60", "release"]
    Rectangle {
        id: box; x: 5; y: 5; width: 40; height: 40
        onXChanged: console.log("x", x, y)
        onYChanged: console.log("y", x, y)
        MouseArea {
            anchors.fill: parent
            drag.target: box; drag.minimumY: 0; drag.maximumY: 100
            drag.onActiveChanged: console.log("active", drag.active)
            onPressed: m => console.log("pressed", m.x, m.y, drag.threshold, drag.axis, drag.minimumX, drag.smoothed, drag.filterChildren)
            onPositionChanged: m => console.log("position", m.x, m.y)
            onReleased: m => console.log("released", m.x, m.y, drag.active, m.isClick)
            onClicked: console.log("clicked")
        }
    }
}
