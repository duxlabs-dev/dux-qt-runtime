// Qt 6.8
import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call click"].concat(Script.both(["40 20"]), ["call right"], Script.mouse("right", ["40 20"]), ["call handle"], Script.both(Script.line(250, 100, 250, 40)), ["call drag"], Script.both(Script.line(40, 100, 40, 40)))
    function click() {
        console.log("-- click");
    }
    function right() {
        console.log("-- right");
    }
    function drag() {
        console.log("-- drag");
    }
    function handle() {
        console.log("-- handle");
    }
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        onDraggingChanged: console.log("page dragging", dragging)
        Column {
            Repeater {
                model: 10
                Item {
                    id: card
                    required property int index
                    width: 300
                    height: 80
                    MouseArea {
                        id: layer
                        width: 200
                        height: 80
                        onPressed: console.log(card.index, "pressed")
                        onClicked: console.log(card.index, "clicked")
                        onCanceled: console.log(card.index, "canceled")
                    }
                    DragHandler {
                        parent: layer
                        target: null
                        grabPermissions: PointerHandler.CanTakeOverFromItems | PointerHandler.CanTakeOverFromHandlersOfDifferentType
                        onGrabChanged: t => console.log(card.index, "grab", t)
                        onActiveChanged: console.log(card.index, "drag", active)
                    }
                    TapHandler {
                        acceptedButtons: Qt.RightButton
                        onTapped: console.log(card.index, "menu")
                    }
                    Item {
                        x: 200
                        width: 100
                        height: 80
                        DragHandler {
                            target: null
                            xAxis.enabled: false
                            onGrabChanged: t => console.log(card.index, "handle grab", t)
                            onActiveChanged: console.log(card.index, "handle", active)
                        }
                    }
                }
            }
        }
    }
}
