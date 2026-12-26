import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100", "wait 30", "touch press 1 200 100", "wait 30", "touch move 0 90 95 move 1 210 95", "wait 30", "touch move 0 80 90 move 1 220 90", "wait 30", "touch move 0 60 80 move 1 240 80", "wait 30","touch move 0 60 40 move 1 240 40", "wait 30","call r", "touch release 0 60 40 release 1 240 40", "wait 30", "call r", "touch press 0 100 300", "wait 30", "touch move 0 100 280", "wait 30", "touch move 0 100 240", "wait 30","touch move 0 100 200", "wait 30", "call r", "touch release 0 100 200"]
    function r() { console.log("y", fl.contentY, fl.moving, fl.dragging) }
    Item { id: b }
    Flickable { id: fl; anchors.fill: parent; contentHeight: 2000; contentWidth: 400; onDraggingChanged: console.log("dragging", dragging)
    PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active) } }
}
