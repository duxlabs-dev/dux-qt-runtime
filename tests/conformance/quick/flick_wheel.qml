import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["wheel 50 50 0 -120", "wait 700", "call report", "wheel 50 50 0 120", "wait 700", "call report", "wheel 50 50 0 120", "wait 100", "call report"]
    function report() { console.log(f.contentX, f.contentY, f.moving) }
    MouseArea { anchors.fill: parent; onWheel: w => console.log("under", w.angleDelta.x, w.angleDelta.y) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onMovementStarted: console.log("started"); onMovementEnded: console.log("ended"); onFlickStarted: console.log("flick"); onFlickEnded: console.log("flick ended")
    }
}
