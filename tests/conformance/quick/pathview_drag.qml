import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var input: ["press 105 45","release","click 105 45","press 105 45","move 90 45","move 80 45","move 70 45","move 70 80","call g","after 200","move 70 80","after 200","release 70 80","wait 500","call g","press 100 95","move 130 95","move 160 95","call g","after 200","release 160 95","wait 500","call g","press 200 5","move 230 5","move 260 5","release 260 5","call g","call off","press 100 50","move 130 50","move 160 50","release 160 50","call g"]
  property int n: 0
  function g() { s("s" + ++n) }
  function off() { v.interactive = false }
  PathView { id: v; width: 300; height: 100; model: 10; dragMargin: 42
    onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me"); onMovingChanged: console.log("moving", moving); onDraggingChanged: console.log("dragging", dragging); onFlickingChanged: console.log("flicking", flicking); onDragStarted: console.log("ds"); onDragEnded: console.log("de"); onFlickStarted: console.log("fs"); onFlickEnded: console.log("fe")
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } }
    delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20; MouseArea { anchors.fill: parent; onPressed: console.log("press", index); onClicked: console.log("click", index); onCanceled: console.log("canceled", index) } } }
}
