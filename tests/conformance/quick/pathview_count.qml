import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var steps: []; property int at: 0
  Timer { interval: 150; running: true; repeat: true; onTriggered: { if (at) s("then"); if (at < steps.length) { console.log("step", at); steps[at++]() } else Qt.quit() } }
  PathView { id: v; width: 300; height: 100; highlightMoveDuration: 60; model: 10; pathItemCount: 4; onPathItemCountChanged: console.log("pic", pathItemCount)
    onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me")
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } }
    delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20; Component.onCompleted: console.log("made", index); Component.onDestruction: console.log("gone", index) } }
  Component.onCompleted: { s("start"); steps = [ () => v.offset = 1, () => v.cacheItemCount = 2, () => v.offset = 1.4, () => v.offset = 3, () => v.cacheItemCount = 0, () => v.pathItemCount = 0, () => v.pathItemCount = undefined, () => v.pathItemCount = 20, () => v.pathItemCount = 3 ] }
}
