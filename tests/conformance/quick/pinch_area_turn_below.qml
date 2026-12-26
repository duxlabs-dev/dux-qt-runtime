import QtQuick
import "pinch_scripts/Area.js" as Log
Window { Component.onCompleted: console.log('15:90')
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 80 100 move 1 220 100", "wait 30", "touch move 0 70 120 move 1 230 130", "wait 30", "touch move 0 70 130 move 1 230 120", "wait 30", "touch release 0 70 120 release 1 230 130", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80; scale: 1.2; rotation: 10 }
        PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; minimumRotation: 15; maximumRotation: 90; minimumScale: 2; maximumScale: 1 } }
}
