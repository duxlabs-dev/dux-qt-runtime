import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var input: ["call snap","press 150 50","move 139 50","move 125 50","move 111 50","release 111 50","wait 900","call g","call one","press 150 50","move 161 50","move 175 50","move 189 50","release 189 50","wait 900","call g"]
  property int n: 0
  function g() { s("s" + ++n) }
  function snap() { v.flickDeceleration = 200; v.snapMode = PathView.SnapToItem }
  function one() { v.flickDeceleration = 200; v.snapMode = PathView.SnapOneItem }
  PathView { id: v; width: 300; height: 100; model: 10; dragMargin: 10
    onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me"); onMovingChanged: console.log("moving", moving); onDraggingChanged: console.log("dragging", dragging); onFlickingChanged: console.log("flicking", flicking); onDragStarted: console.log("ds"); onDragEnded: console.log("de"); onFlickStarted: console.log("fs"); onFlickEnded: console.log("fe")
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } } delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20 } }
}
