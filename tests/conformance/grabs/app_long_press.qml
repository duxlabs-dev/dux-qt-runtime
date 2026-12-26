import QtQuick
import "scripts/Script.js" as Script

Window {
    visible: true
    width: 300
    height: 200
    property var input: ["call held", "press 40 100", "wait 200"].concat(Script.line(40, 100, 42, 40).slice(1).map(p => "move " + p), ["release", "wait 450", "call finger", "touch press 0 40 100", "wait 200"], [].concat(...Script.line(40, 100, 42, 40).slice(1).map(p => ["touch move 0 " + p, "wait 20"])), ["touch release 0 42 40", "wait 450", "call quick"], Script.both(Script.line(40, 100, 42, 40)))
    function quick() {
        console.log("-- quick");
    }
    function held() {
        console.log("-- held");
    }
    function finger() {
        console.log("-- finger");
    }
    Flickable {
        anchors.fill: parent
        contentHeight: 900
        onDraggingChanged: console.log("strip dragging", dragging)
        Column {
            Repeater {
                model: 10
                MouseArea {
                    id: app
                    required property int index
                    property bool holding: false
                    property bool moving: false
                    width: 300
                    height: 60
                    preventStealing: holding || moving
                    onPressed: {
                        hold.restart();
                        console.log(index, "pressed");
                    }
                    onPositionChanged: m => {
                        if (holding && !moving) {
                            moving = true;
                            console.log(index, "moving");
                        }
                    }
                    onReleased: {
                        hold.stop();
                        console.log(index, "released", moving);
                        holding = false;
                        moving = false;
                    }
                    onCanceled: {
                        hold.stop();
                        console.log(index, "canceled");
                        holding = false;
                        moving = false;
                    }
                    onClicked: console.log(index, "clicked")
                    Timer {
                        id: hold
                        interval: 100
                        onTriggered: {
                            app.holding = true;
                            console.log(app.index, "holding");
                        }
                    }
                }
            }
        }
    }
}
