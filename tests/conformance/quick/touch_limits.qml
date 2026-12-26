// Qt 6.8
import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["touch press 0 10 10", "wait 30", "touch press 1 50 50", "wait 30", "touch press 2 70 50", "wait 30", "touch move 0 15 10", "wait 30", "touch release 2 70 50", "wait 30", "touch release 1 50 50", "wait 30"]
    MultiPointTouchArea {
        id: m; width: 100; height: 100; minimumTouchPoints: 2; maximumTouchPoints: 2
        touchPoints: [TouchPoint { id: one; onPressedChanged: console.log("one", pressed); onXChanged: console.log("one x", x) }, TouchPoint { id: two }]
        function log(what, all) { console.log(what, all.map(p => [p.pointId, p.x, p.y, p.startX, p.previousX, p.sceneX, p.pressed, p === one, p === two, p.pressure, p.area, p.velocity.x > 0].join(" ")).join(" | ")) }
        onPressed: p => log("pressed", p)
        onUpdated: p => log("updated", p)
        onReleased: p => log("released", p)
        onTouchUpdated: p => log("touch", p)
        onCanceled: p => log("canceled", p)
        onGestureStarted: g => { console.log("gesture", g.touchPoints.length, g.dragThreshold) }
    }
}
