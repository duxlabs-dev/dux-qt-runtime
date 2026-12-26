import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property bool down: false
    property var input: ["call range"].concat(Script.both(Script.line(20, 80, 150, 90)), ["call tap"], Script.both(["20 80"]), ["call event"], Script.both(Script.line(20, 10, 80, 40)), ["call click"], Script.both(["20 10"]))
    function range() {
        console.log("-- range");
    }
    function tap() {
        console.log("-- tap");
    }
    function event() {
        console.log("-- event");
    }
    function click() {
        console.log("-- click");
    }
    Grid {
        columns: 3
        DragHandler {
            enabled: !down
            target: null
            onActiveChanged: console.log("range", active, centroid.pressPosition)
            onGrabChanged: t => console.log("range grab", t)
        }
        Repeater {
            model: 6
            Item {
                id: cell
                required property int index
                width: 100
                height: 100
                TapHandler {
                    onTapped: console.log(cell.index, "tapped")
                    onDoubleTapped: console.log(cell.index, "double")
                }
                MouseArea {
                    property bool dragging: false
                    width: 100
                    height: 20
                    acceptedButtons: Qt.LeftButton | Qt.RightButton
                    preventStealing: true
                    hoverEnabled: true
                    onPressed: {
                        down = true;
                        console.log(cell.index, "event pressed");
                    }
                    onPositionChanged: m => {
                        if (m.buttons && !dragging && Math.hypot(m.x - 20, m.y - 10) > 8) {
                            dragging = true;
                            console.log(cell.index, "event drag");
                        }
                    }
                    onReleased: {
                        console.log(cell.index, "event released", dragging);
                        dragging = false;
                        down = false;
                    }
                    onCanceled: {
                        console.log(cell.index, "event canceled");
                        dragging = false;
                        down = false;
                    }
                    onClicked: console.log(cell.index, "event clicked")
                }
            }
        }
    }
}
