import QtQuick
Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 20 20", "wait 30", "touch move 0 40 40", "wait 30", "call s", "touch move 0 50 50", "wait 30", "call s", "touch release 0 50 50", "wait 30", "call t", "touch press 0 20 20", "wait 30", "touch move 0 40 40", "wait 30", "call s", "touch move 0 50 50", "wait 30", "touch release 0 50 50", "wait 30","call m", "press 20 20", "move 40 40", "call s", "move 50 50", "release 50 50"]
    property int n: 0
    function s() { console.log("step") }
    function t() { console.log("within"); h.gesturePolicy = TapHandler.WithinBounds }
    function m() { console.log("mouse"); h.gesturePolicy = TapHandler.DragThreshold }
    TapHandler { id: h; onPressedChanged: console.log("tap", pressed); onGrabChanged: (t, p) => console.log("grab", t); onTapped: console.log("tapped"); onCanceled: console.log("canceled") }
}
