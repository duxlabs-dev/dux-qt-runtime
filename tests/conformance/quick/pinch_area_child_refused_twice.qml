import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100", "wait 30", "touch press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 70 120 move 1 230 130", "wait 30", "touch move 0 70 130 move 1 230 120", "wait 30", "touch release 1 203 100", "wait 30", "touch move 0 103 100", "wait 30", "touch release 0 103 100", "wait 30", "touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch release 0 70 120 release 1 230 130", "wait 30"]
    Item { id: b }
        PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => { p.accepted = false; Log.e("started", p) }; onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      MouseArea { anchors.fill: parent; onPressed: m => console.log("m pressed", m.x, m.y); onPositionChanged: m => console.log("m moved", m.x, m.y); onReleased: console.log("m released"); onCanceled: console.log("m canceled"); onClicked: console.log("m clicked") } }
}
