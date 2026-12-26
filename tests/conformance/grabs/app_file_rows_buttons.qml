import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: [].concat(["call middle"], Script.mouse("middle", ["40 20"]), ["call right"], Script.mouse("right", ["40 20"]))
    function middle() {
        console.log("-- middle");
    }
    function right() {
        console.log("-- right");
    }
    ListView {
        id: view
        anchors.fill: parent
        model: 20
        onDraggingChanged: console.log("list dragging", dragging)
        WheelHandler {
            acceptedDevices: PointerDevice.Mouse
        }
        delegate: Item {
            id: surface
            required property int index
            width: 300
            height: 40
            HoverHandler {
                cursorShape: Qt.PointingHandCursor
            }
            MouseArea {
                width: 150
                height: 40
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                onPressed: m => console.log(surface.index, "pressed", m.button)
                onClicked: m => console.log(surface.index, "clicked", m.button)
                onCanceled: console.log(surface.index, "canceled")
            }
            TapHandler {
                acceptedButtons: Qt.MiddleButton
                onTapped: console.log(surface.index, "middle")
            }
            DragHandler {
                target: null
                onActiveChanged: console.log(surface.index, "drag", active)
                onGrabChanged: t => console.log(surface.index, "grab", t)
            }
        }
        MouseArea {
            parent: view.contentItem
            width: 300
            height: 800
            z: 2
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            preventStealing: true
            onPressed: m => {
                m.accepted = m.x > 150;
                console.log("band pressed", m.accepted);
            }
            onPositionChanged: m => console.log("band", m.x)
            onReleased: console.log("band released")
            onCanceled: console.log("band canceled")
        }
    }
}
