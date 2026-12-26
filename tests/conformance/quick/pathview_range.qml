import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var steps: []; property int at: 0
  Timer { interval: 150; running: true; repeat: true; onTriggered: { if (at) s("then"); if (at < steps.length) { console.log("step", at); steps[at++]() } else Qt.quit() } }
  PathView { id: v; width: 300; height: 100; highlightMoveDuration: 60; model: 10; highlight: Item { width: 4; height: 4 } preferredHighlightBegin: 0.25; preferredHighlightEnd: 0.47; highlightRangeMode: PathView.ApplyRange
    onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me")
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } } delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20 } }
  Component.onCompleted: { s("start"); steps = [ () => v.currentIndex = 2, () => v.currentIndex = 7, () => v.currentIndex = 8, () => v.offset = 2, () => v.highlightRangeMode = PathView.StrictlyEnforceRange, () => v.currentIndex = 3, () => v.preferredHighlightBegin = 0.4, () => { v.preferredHighlightEnd = 0.1; v.preferredHighlightBegin = 0 }, () => v.highlightRangeMode = PathView.NoHighlightRange, () => v.highlightRangeMode = PathView.ApplyRange ] }
}
