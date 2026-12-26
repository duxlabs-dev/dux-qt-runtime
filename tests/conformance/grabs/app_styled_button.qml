import QtQuick
import "scripts/Script.js" as Script

import QtQuick.Templates as T

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call click"].concat(Script.both(["40 20"]), ["call right"], Script.mouse("right", ["40 20"]), ["call moved"], Script.mouse("right", ["40 20", "42 22", "50 24"]), ["call middle"], Script.mouse("middle", Script.line(40, 20, 60, 30)))
    function click() {
        console.log("-- click");
    }
    function right() {
        console.log("-- right");
    }
    function moved() {
        console.log("-- moved");
    }
    function middle() {
        console.log("-- middle");
    }
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        onDraggingChanged: console.log("page dragging", dragging)
        Column {
            Repeater {
                model: 10
                T.Button {
                    focusPolicy: Qt.StrongFocus
                    id: b
                    required property int index
                    width: 200
                    height: 60
                    onPressed: console.log(index, "pressed")
                    onReleased: console.log(index, "released")
                    onClicked: console.log(index, "clicked")
                    onCanceled: console.log(index, "canceled")
                    HoverHandler {}
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: console.log(b.index, "menu")
                    }
                    background: Rectangle {
                        DragHandler {
                            target: null
                            dragThreshold: 0
                            acceptedButtons: Qt.AllButtons & ~Qt.LeftButton
                            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
                            grabPermissions: b.pressed ? PointerHandler.CanTakeOverFromItems : PointerHandler.TakeOverForbidden
                            onGrabChanged: t => console.log(b.index, "grab", t)
                        }
                    }
                }
            }
        }
    }
}
