import QtQuick

Window {
    id: win
    visible: true; width: 200; height: 100
    property var input: ["move 20 20", "call report", "press 20 20", "call report", "move 60 20", "move 80 20", "call report", "call off", "call report", "release"]
    function report() { console.log(h.hovered, h.active, t.pressed, t.active, d.active, h.point.position, h.point.scenePosition) }
    function off() { d.enabled = false }
    Item { width: 100; height: 100
        HoverHandler { id: h }
        TapHandler { id: t }
        DragHandler { id: d; target: null; onActiveChanged: console.log("drag", active); onCanceled: console.log("canceled"); onGrabChanged: (g, p) => console.log("grab", g) } }
}
