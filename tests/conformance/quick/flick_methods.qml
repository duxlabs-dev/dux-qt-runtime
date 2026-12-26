import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["call a", "wait 50", "call stop", "call b", "wait 700", "call report", "call c", "call report", "call d", "wait 900", "call report"]
    function report() { console.log(f.contentX, f.contentY, f.moving, f.flicking) }
    function a() { f.flick(0, -1000); console.log("a", f.moving, f.flicking, f.verticalVelocity) }
    function stop() { f.cancelFlick(); console.log("stop", f.contentY > 0, f.moving, f.flicking) }
    function b() { f.contentY = -50; f.returnToBounds(); console.log("b", f.moving, f.contentY) }
    function c() { f.interactive = false; f.flick(0, -500); console.log("c", f.moving) }
    function d() { f.contentY = 0; f.flick(0, -800) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onMovementStarted: console.log("started"); onMovementEnded: console.log("ended"); onFlickStarted: console.log("flick"); onFlickEnded: console.log("flick ended")
    }
}
