import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 10 10", "move 10 40", "move 30 40", "move 35 50", "release", "press 110 10", "move 112 10", "move 114 10", "move 120 10", "release"]
    Item {
        id: a; width: 40; height: 40
        onXChanged: console.log("a.x", x)
        onYChanged: console.log("a.y", y)
        MouseArea { anchors.fill: parent; drag.target: a; drag.axis: Drag.XAxis }
    }
    Item {
        id: b; x: 100; width: 40; height: 40
        onXChanged: console.log("b.x", x)
        MouseArea { anchors.fill: parent; drag.target: b; drag.threshold: 0; drag.smoothed: false }
    }
}
