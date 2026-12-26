import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    visible: true; width: 400; height: 400
    property var input: ["pinch begin 100 100", "wait 30", "pinch update 100 100 1.2 0", "wait 30", "pinch update 100 100 1.5 10", "wait 30", "pinch update 110 120 1 30", "wait 30", "pinch update 110 120 0.1 0", "wait 30", "pinch end 110 120", "wait 30", "pinch begin 100 100", "wait 30", "pinch update 100 100 1.1", "wait 30", "pinch end 100 100", "wait 30"]
    Rectangle { id: b; x: 50; y: 60; width: 100; height: 80; scale: 1.2; rotation: 10 }
    PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      pinch { target: b; minimumScale: 0.5; maximumScale: 1.8; minimumRotation: -20; maximumRotation: 45; dragAxis: Pinch.XAndYAxis; minimumX: 0; maximumX: 120; minimumY: 10; maximumY: 100 } }
}
