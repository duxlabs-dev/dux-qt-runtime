import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 528
    property int n: 0
    property var input: ["move 60 219", "press 60 219", "call mark", "move 60 214", "wait 20", "call mark", "move 60 208", "wait 20", "call mark", "move 60 207", "wait 20", "call mark", "move 60 206", "wait 20", "call mark", "move 60 200", "wait 20", "call mark", "move 60 190", "wait 20", "call mark", "release", "wait 20"]
    function mark() {
        console.log("-- move", ++n);
    }
    ListView {
        anchors.fill: parent
        model: 14
        onDraggingChanged: console.log("scroll", dragging)
        onContentYChanged: if (dragging)
            console.log("y", contentY.toFixed(1))
        delegate: Item {
            objectName: index
            width: 300
            height: 38
            Item {
                anchors.fill: parent
                z: -1
                MouseArea {
                    anchors.fill: parent
                    onPressed: console.log("press")
                    onCanceled: console.log("cancel")
                    onPositionChanged: m => console.log("pos", m.y)
                    onReleased: console.log("released")
                }
            }
            Item {
                anchors.fill: parent
                DragHandler {
                    target: null
                    onActiveChanged: console.log("drag", active)
                    onActiveTranslationChanged: console.log("t", activeTranslation.y)
                    onGrabChanged: (t, p) => console.log("grab", t)
                }
            }
        }
    }
    HoverHandler {
        onPointChanged: Script.watch(point.device)
    }
}
