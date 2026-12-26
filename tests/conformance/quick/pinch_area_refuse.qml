import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 60 100 move 1 240 100", "wait 30", "touch release 0 60 100 release 1 240 100", "wait 30", "call off", "touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 60 100 move 1 240 100", "wait 30", "touch release 0 60 100 release 1 240 100", "wait 30"]
    function off() { console.log("off"); a.enabled = false }
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80 }
    MouseArea { anchors.fill: parent; onPressed: console.log("behind pressed"); onReleased: console.log("behind released"); onCanceled: console.log("behind canceled") }
    PinchArea { id: a; anchors.fill: parent; onPinchStarted: p => { p.accepted = false; Log.e("started", p) } onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); pinch.target: b }
}
