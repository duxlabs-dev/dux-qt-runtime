import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "call drop", "release", "click 60 10", "press 110 10", "call move", "release 110 10"]
    function drop() { gone.destroy(); console.log("destroyed") }
    function move() { moved.x = 0; console.log("moved", moved.pressed, moved.containsMouse) }
    MouseArea { id: under; anchors.fill: parent; onPressed: console.log("under"); onReleased: console.log("under released") }
    MouseArea { id: gone; width: 50; height: 50; onPressed: console.log("gone pressed"); onCanceled: console.log("gone canceled") }
    MouseArea { x: 50; width: 50; height: 50; onPressed: console.log("clipped side") }
    Item { x: 50; width: 20; height: 20; clip: true
        MouseArea { width: 50; height: 50; onPressed: console.log("clipped") } }
    MouseArea { id: moved; x: 100; width: 50; height: 50; onClicked: console.log("moved clicked"); onReleased: console.log("moved released", containsMouse) }
}
