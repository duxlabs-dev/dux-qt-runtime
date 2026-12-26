import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call down"].concat(Script.both(Script.line(40, 40, 42, 130)), ["call across"], Script.both(Script.line(40, 40, 140, 44)), ["call slanted"], Script.both(Script.line(40, 40, 100, 100)))
    function down() {
        console.log("-- down");
    }
    function across() {
        console.log("-- across");
    }
    function slanted() {
        console.log("-- slanted");
    }
    Item {
        anchors.fill: parent
        Flickable {
            anchors.fill: parent
            contentHeight: 900
            onDraggingChanged: console.log("grid dragging", dragging)
            MouseArea {
                id: area
                property bool pan: false
                property real px
                property real py
                property bool selecting: false
                width: 300
                height: 900
                acceptedButtons: Qt.LeftButton
                preventStealing: !pan
                onPressed: m => {
                    px = m.x;
                    py = m.y;
                    console.log("pressed");
                }
                onPositionChanged: m => {
                    const dx = Math.abs(m.x - px), dy = Math.abs(m.y - py);
                    if (!selecting) {
                        pan = dx > dy && dx > 10;
                        if (pan || dy < 20)
                            return;
                        selecting = true;
                        console.log("selecting");
                    }
                }
                onReleased: {
                    console.log("released", selecting, pan);
                    selecting = false;
                    pan = false;
                }
                onCanceled: {
                    console.log("canceled", selecting, pan);
                    selecting = false;
                    pan = false;
                }
            }
        }
        DragHandler {
            target: null
            yAxis.enabled: false
            onActiveChanged: console.log("slide", active)
            onGrabChanged: t => console.log("slide grab", t)
        }
    }
}
