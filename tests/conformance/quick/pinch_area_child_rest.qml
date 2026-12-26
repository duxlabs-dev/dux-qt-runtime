import QtQuick
import "pinch_scripts/Area.js" as Log
Window {
    Component.onCompleted: console.log("nothing pinches")
    visible: true; width: 400; height: 400
    property var input: ["touch press 0 100 100 press 1 200 100", "wait 30", "touch move 0 97 100 move 1 203 100", "wait 30", "touch release 0 97 100", "wait 30", "touch move 1 205 100", "wait 30", "touch release 1 205 100", "wait 30"]
    Item { id: b }
        PinchArea { id: a; x: 10; y: 5; width: 380; height: 380; onPinchStarted: p => Log.e("started", p); onPinchUpdated: p => Log.e("updated", p); onPinchFinished: p => Log.e("finished", p); onSmartZoom: p => Log.e("smart", p); pinch.onActiveChanged: console.log("activeChanged", pinch.active)
      MouseArea { anchors.fill: parent; onPressed: m => console.log("m pressed", m.x, m.y); onPositionChanged: m => console.log("m moved", m.x, m.y); onReleased: console.log("m released"); onCanceled: console.log("m canceled"); onClicked: console.log("m clicked") } }
}
