import QtQuick
Window { id: win; visible: true; width: 400; height: 200
  function r(n) { return Math.round(n * 10) / 10 }
  function s(m) { let c = []; for (let i = 0; i < v.count; ++i) { let k = v.itemAtIndex(i); if (k) c.push(i + ":" + k.objectName + "@" + r(k.x) + "," + r(k.y) + (k.PathView.onPath ? "" : "-") + (k.PathView.isCurrentItem ? "*" : "")) } console.log(m, v.count, v.currentIndex, v.currentItem ? v.currentItem.objectName : null, r(v.offset), v.moving, c.join(" ")) }
  property var steps: []; property int at: 0
  Timer { interval: 150; running: true; repeat: true; onTriggered: { if (at) s("then"); if (at < steps.length) { console.log("step", at); steps[at++]() } else Qt.quit() } }
  ListModel { id: m }
  PathView { id: v; width: 300; height: 100; highlightMoveDuration: 60; model: m; highlightRangeMode: PathView.NoHighlightRange; offset: 1.25; onCurrentIndexChanged: console.log("ci", currentIndex); onCurrentItemChanged: console.log("it", currentItem ? currentItem.objectName : null); onCountChanged: console.log("count", count); onMovementStarted: console.log("ms"); onMovementEnded: console.log("me"); onOffsetChanged: if (win.edits) console.log("off", r(offset))
    path: Path { startX: 0; startY: 50; PathLine { x: 300; y: 50 } }
    delegate: Item { required property string n; objectName: n; width: 10; height: 20; Component.onCompleted: console.log("made", n); Component.onDestruction: console.log("gone", n) } }
  property bool edits: true
  function fill(a) { for (let i of a) m.append({ n: "d" + i }) }
  Component.onCompleted: { s("start"); steps = [ () => fill([0, 1, 2, 3, 4, 5]), () => m.insert(0, { n: "a" }), () => m.insert(6, { n: "b" }), () => { edits = false; v.currentIndex = 3 }, () => { edits = true; m.insert(1, { n: "c" }) }, () => m.remove(0), () => m.remove(6), () => m.remove(v.currentIndex), () => m.move(0, 4, 1), () => m.move(5, 0, 1), () => m.setProperty(2, "n", "x"), () => m.remove(1, 2), () => m.clear(), () => fill([7, 8]) ] }
}
