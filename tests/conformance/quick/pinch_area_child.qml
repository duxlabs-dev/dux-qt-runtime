import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["press 100 100", "move 110 110", "release 110 110", "touch press 0 100 100", "wait 30", "touch move 0 120 120", "wait 30", "touch press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 60 100 move 1 240 100", "wait 30", "touch release 0 60 100 release 1 240 100", "wait 30"]
    Item { id: b }
    PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      MouseArea { anchors.fill: parent; onPressed: m => console.log("child pressed", m.x, m.y); onPositionChanged: m => console.log("child moved", m.x, m.y); onReleased: console.log("child released"); onCanceled: console.log("child canceled"); onClicked: console.log("child clicked") } }
}
