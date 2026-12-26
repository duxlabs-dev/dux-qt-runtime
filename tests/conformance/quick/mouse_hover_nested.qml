import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 5 5", "move 30 30", "move 80 80", "move 5 5", "move 120 60"]
    component Area: MouseArea {
        hoverEnabled: true
        onEntered: console.log("entered", objectName)
        onExited: console.log("exited", objectName)
        onPositionChanged: m => console.log("position", objectName, m.x, m.y)
    }
    Area {
        objectName: "under"; width: 200; height: 100
        Area {
            objectName: "parent"; width: 100; height: 100
            Area { objectName: "child"; x: 20; y: 20; width: 40; height: 40 }
            Item {
                x: 70; y: 70; width: 30; height: 30
                Area { objectName: "deep"; anchors.fill: parent }
            }
        }
    }
    Area { objectName: "sibling"; y: 0; x: 140; width: 20; height: 20 }
}
