import QtQuick
import "scripts/Script.js" as Script

import QtQuick.Templates as T

Window {
    visible: true
    width: 300
    height: 100
    property var input: [].concat(["call click"], Script.mouse("left", ["40 20"]), ["call middle"], Script.mouse("middle", ["40 20"]), ["call right"], Script.mouse("right", ["40 20"]), ["call across"], Script.mouse("left", Script.line(40, 20, 90, 24)))
    function click() {
        console.log("-- click");
    }
    function middle() {
        console.log("-- middle");
    }
    function right() {
        console.log("-- right");
    }
    function across() {
        console.log("-- across");
    }
    Flickable {
        anchors.fill: parent
        contentWidth: 600
        boundsBehavior: Flickable.StopAtBounds
        onDraggingChanged: console.log("strip dragging", dragging)
        Row {
            Repeater {
                model: 6
                T.AbstractButton {
                    focusPolicy: Qt.StrongFocus
                    id: tab
                    required property int index
                    width: 100
                    height: 40
                    onPressed: console.log(index, "pressed")
                    onClicked: console.log(index, "clicked")
                    onCanceled: console.log(index, "canceled")
                    HoverHandler {}
                    TapHandler {
                        acceptedButtons: Qt.MiddleButton
                        onTapped: console.log(tab.index, "middle")
                    }
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: console.log(tab.index, "right")
                    }
                    T.AbstractButton {
                        focusPolicy: Qt.StrongFocus
                        x: 80
                        width: 20
                        height: 40
                        onClicked: console.log(tab.index, "close")
                    }
                    DragHandler {
                        target: null
                        yAxis.enabled: false
                        onActiveChanged: console.log(tab.index, "drag", active)
                        onGrabChanged: t => console.log(tab.index, "grab", t)
                    }
                }
            }
        }
    }
}
