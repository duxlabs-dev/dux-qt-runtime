import QtQuick

Window {
    visible: true; width: 300; height: 1000
    property var input: ["press 50 900", "move 50 880", "move 50 860", "move 50 840", "move 50 820", "move 50 800", "move 50 780", "release", "call report", "wait 20", "press 50 900", "move 50 880", "move 50 860", "move 50 840", "move 50 820", "move 50 800", "move 50 780", "release", "call report", "wait 20", "press 50 900", "move 50 880", "move 50 860", "move 50 840", "move 50 820", "move 50 800", "move 50 780", "release", "call report", "wait 20", "press 50 500", "move 50 520", "move 50 540", "move 50 560", "move 50 580", "move 50 600", "move 50 620", "release", "call report", "press 50 500", "call held", "release", "call held", "press 50 900", "move 50 880", "move 50 860", "move 50 840", "move 50 820", "move 50 800", "move 50 780", "release", "call report", "press 50 500", "release", "press 50 900", "move 50 898", "move 50 896", "move 50 894", "move 50 892", "move 50 890", "move 50 888", "move 50 886", "release", "call report", "press 50 900", "move 50 896", "move 50 888", "move 50 885", "release", "call report", "press 50 900", "move 50 896", "move 50 888", "move 50 883", "release", "call report"]
    function report() { console.log(f.verticalVelocity.toFixed(2), f.flicking) }
    function held() { console.log(f.verticalVelocity > 0, f.contentY > 0, f.flicking) }
    Flickable {
        id: f; width: 300; height: 1000; contentWidth: 300; contentHeight: 1e8; flickDeceleration: 1; maximumFlickVelocity: 2100
        onFlickStarted: console.log("flick"); onFlickEnded: console.log("flick ended")
        MouseArea { width: 300; height: 1000; onPressed: console.log("pressed"); onReleased: console.log("released"); onCanceled: console.log("canceled") }
    }
}
