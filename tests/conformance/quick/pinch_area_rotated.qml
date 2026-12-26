import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 70 130 move 1 230 80", "wait 30", "touch move 0 150 200 move 1 150 60", "wait 30", "touch move 0 230 80 move 1 70 130", "wait 30", "touch move 0 230 200 move 1 70 100", "wait 30", "touch move 0 100 100 move 1 240 90", "wait 30", "touch release 0 0 0 release 1 0 0", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80 }
        PinchArea { id: a; x: 10; y: 5; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; maximumScale: 3; maximumRotation: 90; dragAxis: Pinch.XAndYAxis }
     rotation: 90; width: 300; scale: 0.8 }
}
