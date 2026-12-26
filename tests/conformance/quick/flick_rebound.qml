import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["call go", "call report", "wait 500", "call report"]
    function go() { f.contentY = -100; f.returnToBounds() }
    function report() { console.log(f.contentY, f.moving) }
    Flickable {
        id: f; width: 100; height: 100; contentWidth: 100; contentHeight: 1000
        onMovingChanged: console.log("moving", moving)
        rebound: Transition { onRunningChanged: console.log("running", running); NumberAnimation { properties: "x,y"; duration: 200 } }
    }
}
