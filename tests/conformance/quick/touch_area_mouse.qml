import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 30 30", "move 40 30", "move 80 30", "release", "move 10 10", "call off", "press 30 30", "release"]
    MultiPointTouchArea {
        id: m; width: 100; height: 100
        touchPoints: [TouchPoint { id: one; onPressedChanged: console.log("one", pressed); onXChanged: console.log("one x", x) }, TouchPoint { id: two }]
        function log(what, all) { console.log(what, all.map(p => [p.pointId, p.x, p.y, p.startX, p.previousX, p.sceneX, p.pressed, p === one, p === two, p.pressure, p.area, p.velocity.x > 0].join(" ")).join(" | ")) }
        onPressed: p => log("pressed", p)
        onUpdated: p => log("updated", p)
        onReleased: p => log("released", p)
        onTouchUpdated: p => log("touch", p)
        onCanceled: p => log("canceled", p)
        onGestureStarted: g => { console.log("gesture", g.touchPoints.length, g.dragThreshold) }
    }
    function off() { m.mouseEnabled = false }
}
