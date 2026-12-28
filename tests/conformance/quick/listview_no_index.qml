import QtQuick
// Which changes bring a first current row to a list that has none, when another is set in the same go.
Window { id: win; width: 100; height: 100; visible: true
 component L: ListView { id: v; property string t; property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0
  delegate: Item { required property int index; required property int n; width: 100; height: 25 }
  onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? currentItem.n : "none")
  function fill(n) { for (let i = 0; i < n; i++) m.append({ n: i }) }
  Component.onCompleted: { fill(6); currentIndex = -1 } }
 L { id: a; t: "a" }
 property var all: [a]
 property var acts: [
  ["insert 0", v => { v.m.insert(0, { n: 40 }) }],
  ["insert 0 twice", v => { v.m.insert(0, { n: 41 }); v.m.insert(0, { n: 42 }) }],
  ["append, insert 0", v => { v.m.append({ n: 43 }); v.m.insert(0, { n: 44 }) }],
  ["insert 0, remove 3", v => { v.m.insert(0, { n: 45 }); v.m.remove(3) }],
  ["insert 3, remove 0", v => { v.m.insert(3, { n: 45 }); v.m.remove(0) }],
  ["remove 0, insert 3", v => { v.m.remove(0); v.m.insert(3, { n: 45 }) }],
  ["move up", v => { v.m.move(0, 2, 1) }],
  ["move up, insert 0", v => { v.m.move(0, 2, 1); v.m.insert(0, { n: 46 }) }],
  ["move", v => { v.m.move(3, 1, 1) }],
  ["move first", v => { v.m.move(3, 0, 1) }],
  ["insert 0, move up", v => { v.m.insert(0, { n: 46 }); v.m.move(0, 2, 1) }],
  ["set", v => { v.m.setProperty(0, "n", 50) }],
  ["set, remove", v => { v.m.setProperty(0, "n", 50); v.m.remove(0) }],
  ["clear, fill", v => { v.m.clear(); v.fill(6) }],
  ["clear, fill, insert 0", v => { v.m.clear(); v.fill(6); v.m.insert(0, { n: 47 }) }],
  ["clear, fill, remove 0", v => { v.m.clear(); v.fill(6); v.m.remove(0) }],
  ["clear, fill, move up", v => { v.m.clear(); v.fill(6); v.m.move(0, 2, 1) }],
 ]
 property var steps: acts.reduce((s, a) => { s.push([a[0], v => { a[1](v); v.currentIndex = 4 }], ["-1", v => { v.currentIndex = -1 }]); return s }, [])
 property int n: 0
 Timer { interval: 80; running: true; repeat: true; onTriggered: { if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
