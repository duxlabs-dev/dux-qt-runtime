import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property bool editing: false
    property var input: [].concat(["call tile"], Script.mouse("left", Script.line(40, 20, 100, 24)), ["call click"], Script.mouse("left", ["40 20"]), ["call down"], Script.mouse("left", Script.line(40, 20, 44, 70)), ["call empty"], Script.mouse("left", Script.line(200, 160, 100, 164)))
    function tile() {
        console.log("-- tile");
    }
    function click() {
        console.log("-- click");
    }
    function down() {
        console.log("-- down");
    }
    function empty() {
        editing = false;
        console.log("-- empty");
    }
    Item {
        anchors.fill: parent
        Item {
            width: 100
            height: 50
            MouseArea {
                anchors.fill: parent
                hoverEnabled: true
                onPressed: console.log("tile pressed")
                onClicked: console.log("tile clicked")
                onCanceled: console.log("tile canceled")
            }
            DragHandler {
                target: null
                enabled: editing
                onActiveChanged: console.log("tile drag", active)
            }
            HoverHandler {
                enabled: editing
            }
        }
        MouseArea {
            y: 60
            width: 200
            height: 40
            preventStealing: true
            onPressed: console.log("slider pressed")
            onPositionChanged: m => console.log("slider", m.x)
            onReleased: console.log("slider released")
            onCanceled: console.log("slider canceled")
        }
        MouseArea {
            anchors.fill: parent
            acceptedButtons: Qt.NoButton
            cursorShape: undefined
        }
        DragHandler {
            property bool lock: false
            target: null
            acceptedButtons: Qt.LeftButton
            yAxis.enabled: false
            xAxis.enabled: !lock
            grabPermissions: PointerHandler.CanTakeOverFromItems | PointerHandler.ApprovesCancellation
            onGrabChanged: t => {
                console.log("page grab", t);
                if (t === PointerDevice.GrabPassive)
                    lock = false;
            }
            onActiveChanged: console.log("page drag", active)
            onCentroidChanged: {
                if (active)
                    return;
                const dx = centroid.scenePosition.x - centroid.scenePressPosition.x, dy = centroid.scenePosition.y - centroid.scenePressPosition.y;
                if (Math.abs(dy) > dragThreshold && Math.abs(dy) > Math.abs(dx))
                    lock = true;
            }
        }
    }
}
