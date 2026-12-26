import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 110 110 move 1 210 110", "wait 30", "touch move 0 130 130 move 1 230 130", "wait 30", "touch move 0 150 150 move 1 250 150", "wait 30", "touch press 2 300 300", "wait 30", "touch move 2 310 310", "wait 30", "touch release 2 310 310", "wait 30", "touch move 1 270 150", "wait 30", "touch release 1 270 150", "wait 30", "touch release 0 150 150", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80 }
    PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; dragAxis: Pinch.XAxis; maximumX: 1000 } }
}
