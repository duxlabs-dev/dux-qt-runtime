import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 90 100 move 1 210 100", "wait 30", "touch move 0 80 100 move 1 240 110", "wait 30", "touch move 0 50 90 move 1 280 130", "wait 30", "touch move 0 50 150 move 1 280 330", "wait 30", "touch move 0 50 390 move 1 50 100", "wait 30", "touch release 0 50 390 release 1 50 100", "wait 30"
      , "touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 90 100 move 1 210 100", "wait 30", "touch move 0 80 100 move 1 240 110", "wait 30", "touch release 0 50 390 release 1 50 100", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80; scale: 1.2; rotation: 10; onXChanged: console.log("x", x); onYChanged: console.log("y", y); onScaleChanged: console.log("scale", Log.f(scale)); onRotationChanged: console.log("rotation", Log.f(rotation)) }
    PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; minimumScale: 0.5; maximumScale: 1.8; minimumRotation: -20; maximumRotation: 45; dragAxis: Pinch.XAndYAxis; minimumX: 0; maximumX: 120; minimumY: 10; maximumY: 100 } }
}
