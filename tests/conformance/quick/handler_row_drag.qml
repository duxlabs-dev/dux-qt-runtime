import QtQuick
Window {
    visible: true
    width: 300
    height: 528
    property var input: ["press 60 219", "move 60 194", "move 60 129", "move 60 34", "move 60 29", "release"]
    ListView {
        anchors.fill: parent
        model: 14
        onDraggingChanged: console.log("scroll", dragging)
        delegate: Item {
            width: 300
            height: 38
            MouseArea {
                anchors.fill: parent
                onPressed: console.log("press")
                onCanceled: console.log("cancel")
            }
            DragHandler {
                target: null
                onActiveChanged: console.log("drag", active)
                onGrabChanged: (t, p) => console.log("grab", t)
            }
        }
    }
}
