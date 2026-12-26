import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, r(v.highlightItem.x), r(v.highlightItem.y), c.join(" ")) }
  property var steps: []; property int at: 0
  Timer { interval: 150; running: true; repeat: true; onTriggered: { if (at) s("then"); if (at < steps.length) { console.log("step", at); steps[at++]() } else Qt.quit() } }
  PathView { id: v; width: 300; height: 100; highlightMoveDuration: 60; model: 6; highlight: Item { width: 4; height: 4 }
    onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me"); onHighlightItemChanged: console.log("hi")
    path: Path { id: p; startX: 0; startY: 50; PathAttribute { name: "z"; value: 0 } PathAttribute { name: "s"; value: 1 } PathLine { id: l; x: 300; y: 50 } PathAttribute { name: "z"; value: 10 } PathAttribute { name: "s"; value: 2 } }
    delegate: Item { required property int index; objectName: "d" + index; width: 10; height: 20; z: PathView.z; scale: PathView.s; Component.onCompleted: console.log("made", index, PathView.onPath, r(PathView.s), PathView.view === v, PathView.isCurrentItem, x); Component.onDestruction: console.log("gone", index); PathView.onOnPathChanged: console.log("on", index, PathView.onPath); PathView.onIsCurrentItemChanged: console.log("cur", index, PathView.isCurrentItem) } }
  function a() { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(r(k.z) + "/" + r(k.scale)) } console.log(c.join(" ")) }
  Component.onCompleted: { s("start"); a(); steps = [ () => v.offset = 1.5, a, () => l.y = 80, () => { v.path = q; v.offset = 0 }, a, () => v.highlight = null ] }
  Path { id: q; startX: 300; startY: 20; PathAttribute { name: "s"; value: 1 } PathAttribute { name: "z"; value: 3 } PathLine { x: 0; y: 20 } }
}
