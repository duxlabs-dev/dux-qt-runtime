import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["wheel 50 50 0 0 0 0 begin", "wheel 50 50 0 -40 0 -20 update", "wheel 50 50 0 -40 0 -20 update", "wheel 50 50 0 -40 0 -20 update", "wheel 50 50 0 -40 0 -20 update", "wheel 50 50 0 -40 0 -20 momentum", "wheel 50 50 0 -40 0 -20 momentum", "wheel 50 50 0 0 0 0 end", "wait 700", "call report", "wheel 50 50 0 -40 0 -20", "wheel 50 50 0 -40 0 -20", "wheel 50 50 0 -40 0 -20", "wait 700", "call report"]
    function report() { console.log(f.contentX, f.contentY, f.moving) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onMovingChanged: console.log("moving", moving)
        onMovementStarted: console.log("started"); onMovementEnded: console.log("ended"); onFlickStarted: console.log("flick"); onFlickEnded: console.log("flick ended")
    }
}
