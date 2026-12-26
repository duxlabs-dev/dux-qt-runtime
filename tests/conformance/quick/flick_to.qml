import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["call a", "call report", "wait 700", "call report", "call b", "wait 1000", "call report"]
    function a() { f.flickTo(Qt.point(0, 100)) }
    function b() { f.flickToChild(c, Flickable.AlignTop) }
    function report() { console.log(f.contentX, f.contentY, f.moving, f.flicking) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onMovementStarted: console.log("started"); onMovementEnded: console.log("ended"); onFlickStarted: console.log("flick"); onFlickEnded: console.log("flick ended")
        Item { id: c; y: 300; width: 10; height: 10 }
    }
}
