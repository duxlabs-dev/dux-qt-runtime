import QtQuick

Buttons {
    property var before: ["press 100 520", "move 110 520", "move 125 520", "move 140 520"]
    property var steps: ["move 160 510", "move 180 500", "move 200 490", "move 180 500", "move 160 510", "move 140 520"]
    Rectangle {
        x: 60
        y: 500
        width: 120
        height: 40
        radius: 8
        color: "#4f378b"
        DragHandler {}
        Text {
            anchors.centerIn: parent
            text: "Drag me"
            color: "white"
        }
    }
}
