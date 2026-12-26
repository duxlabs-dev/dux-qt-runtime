import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var input: [
    "press 200 100", "move 200 120", "move 190 140", "move 170 160", "move 140 178", "after 200", "move 140 178", "after 100", "release 140 178", "call g",
    "press 200 90", "move 200 80", "move 195 60", "move 180 45", "after 200", "move 180 45", "after 100", "release 180 45", "call g",
    "press 190 100", "move 200 120", "move 190 140", "move 170 160", "move 140 178", "after 200", "move 140 178", "after 100", "release 140 178", "call drag",
    "press 190 90", "move 200 80", "move 195 60", "move 180 45", "after 200", "move 180 45", "after 100", "release 180 45", "call drag"
  ]
  function drag() { console.log("drag", v.count, v.currentIndex, v.currentItem.objectName, r(v.offset), v.moving, v.dragging, v.flicking) }
  property int n: 0
  function g() { s("s" + ++n) }
  PathView { id: v; width: 200; height: 200; model: 8; highlightRangeMode: PathView.NoHighlightRange; dragMargin: 100
    onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me"); onMovingChanged: console.log("moving", moving); onDraggingChanged: console.log("dragging", dragging); onFlickingChanged: console.log("flicking", flicking); onDragStarted: console.log("ds"); onDragEnded: console.log("de"); onFlickStarted: console.log("fs"); onFlickEnded: console.log("fe")
    path: Path { startX: 190; startY: 100; PathArc { x: 10; y: 100; radiusX: 90; radiusY: 90 } PathArc { x: 190; y: 100; radiusX: 90; radiusY: 90 } }
    delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20 } }
}
