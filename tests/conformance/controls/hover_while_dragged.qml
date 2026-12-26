import QtQuick
import QtQuick.Controls

// A handler that drags leaves hovering to what is below the pointer.
Window {
    visible: true
    width: 400; height: 100
    property var input: ["move 100 20", "wait 50", "press 100 20", "move 104 20", "move 108 20", "move 112 20", "move 116 20", "wait 50", "move 170 20", "move 250 20", "wait 100", "call says", "release 250 20", "wait 100", "call says", "move 251 20", "wait 50", "call says"]
    function says() { console.log("tab", tab.hovered, "close", close.hovered, "area", area.containsMouse, "other", other.hovered) }
    Button {
        id: tab
        width: 200; height: 40
        focusPolicy: Qt.NoFocus; hoverEnabled: true
        AbstractButton {
            id: close
            x: 90; width: 30; height: 40
            focusPolicy: Qt.NoFocus; hoverEnabled: true
            onHoveredChanged: console.log("close hovered", hovered)
            onPressedChanged: console.log("close pressed", pressed)
            onCanceled: console.log("close canceled")
            MouseArea {
                id: area
                acceptedButtons: Qt.NoButton
                anchors.fill: parent
                hoverEnabled: true
                onContainsMouseChanged: console.log("area", containsMouse)
                onPressedChanged: console.log("area pressed", pressed)
                onCanceled: console.log("area canceled")
            }
        }
        DragHandler { target: null; onActiveChanged: console.log("drag", active) }
    }
    Button { id: other; x: 200; width: 200; height: 40; hoverEnabled: true; onHoveredChanged: console.log("other hovered", hovered) }
    Rectangle { x: 380; y: 60; width: 10; height: 10; color: "red"; RotationAnimation on rotation { running: true; loops: Animation.Infinite; from: 0; to: 360; duration: 700 } }
}
