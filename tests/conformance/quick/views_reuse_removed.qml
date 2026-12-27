import QtQuick
Item { id: root
    width: 100; height: 100
    ListModel { id: m }
    ListView { id: v; width: 100; height: 60; cacheBuffer: 0; reuseItems: true; model: m
      delegate: Item { id: it; required property int index; required property int n; property int at: index; width: 10; height: 20; onAtChanged: console.log("at", at, n); onNChanged: console.log("n", index, n); ListView.onPooled: console.log("pooled", n); ListView.onReused: console.log("reused", index, n); Component.onCompleted: console.log("made", index, n); Component.onDestruction: if (root.s < 14) console.log("unmade", index, n) } }
    property var steps: [
      () => { for (let i = 0; i < 20; i++) m.append({ n: i }) },
      () => { v.contentY = 40 },
      () => { m.setProperty(0, "n", 50) },
      () => { m.move(1, 9, 1) },
      () => { m.insert(0, { n: 60 }) },
      () => { m.remove(1) },
      () => { v.contentY = 0 },
      () => { v.contentY = 400 },
      () => { m.remove(2, 3) },
      () => { m.remove(0) },
      () => { v.contentY = 0 },
      () => { v.contentY = 100 },
      () => { m.clear() },
      () => { m.append({ n: 1 }) },
    ]
    property int s: 0
    Timer { interval: 20; running: true; repeat: true; onTriggered: { if (s === steps.length) return Qt.quit(); console.log("--", s); steps[s++](); v.forceLayout() } }
}
