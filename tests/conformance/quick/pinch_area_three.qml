import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 70 100 move 1 230 100", "wait 30", "touch press 2 300 300", "wait 30", "touch move 2 310 310", "wait 30", "touch move 0 60 100", "wait 30", "touch release 0 60 100", "wait 30", "touch move 1 250 100", "wait 30", "touch move 2 330 330", "wait 30", "touch release 1 0 0 release 2 0 0", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80 }
        PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; maximumScale: 3; maximumRotation: 90; dragAxis: Pinch.XAndYAxis } }
}
