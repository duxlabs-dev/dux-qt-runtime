import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call handle"].concat(Script.both(Script.line(40, 20, 42, 80)), ["call body"], Script.both(Script.line(40, 100, 42, 150)), ["call click"], Script.both(["40 20"]))
    function handle() {
        console.log("-- handle");
    }
    function body() {
        console.log("-- body");
    }
    function click() {
        console.log("-- click");
    }
    Flickable {
        anchors.fill: parent
        contentHeight: 600
        onDraggingChanged: console.log("behind dragging", dragging)
        MouseArea {
            anchors.fill: parent
            onPressed: console.log("behind pressed")
        }
    }
    MouseArea {
        anchors.fill: parent
        acceptedButtons: Qt.AllButtons
        preventStealing: true
        hoverEnabled: true
        onClicked: console.log("dismissed")
        onPressed: console.log("scrim pressed")
        onCanceled: console.log("scrim canceled")
    }
    Item {
        anchors.fill: parent
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.AllButtons
            hoverEnabled: true
            onPressed: console.log("sheet pressed")
            onCanceled: console.log("sheet canceled")
            onClicked: console.log("sheet clicked")
        }
        Item {
            width: 300
            height: 48
            HoverHandler {}
            DragHandler {
                target: null
                xAxis.enabled: false
                onActiveChanged: console.log("handle", active, centroid.scenePosition.y - centroid.scenePressPosition.y)
                onGrabChanged: t => console.log("grab", t)
            }
        }
    }
}
