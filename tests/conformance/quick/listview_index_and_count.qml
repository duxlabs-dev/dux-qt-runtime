import QtQuick
// In which order a list tells of its count, index and item when rows and index change in one go.
Window { id: win; width: 100; height: 100; visible: true
 component L: ListView { id: v; property string t; property int start: 0; property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0
  delegate: Item { required property int index; required property int n; width: 100; height: 25 }
  onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? currentItem.n : "none")
  function fill(n) { for (let i = 0; i < n; i++) m.append({ n: i }) }
  Component.onCompleted: fill(start) }
 L { id: a; t: "a"; currentIndex: 2 }
 L { id: b; t: "b"; currentIndex: 2; start: 2 }
 L { id: c; t: "c"; start: 4; currentIndex: 2 }
 L { id: d; t: "d"; currentIndex: -1 }
 L { id: e; t: "e"; }
 property var all: [a, b, c, d, e]
 property var steps: [
  ["add", v => { v.fill(4) }],
  ["0 then beyond", v => { v.currentIndex = 0; v.currentIndex = 6 }],
  ["reach", v => { v.fill(8) }],
  ["beyond again", v => { v.currentIndex = v.count + 2 }],
  ["reach, -1", v => { v.fill(4); v.currentIndex = -1 }],
  ["beyond again", v => { v.currentIndex = v.count + 1 }],
  ["reach, 0", v => { v.fill(4); v.currentIndex = 0 }],
  ["beyond again", v => { v.currentIndex = v.count + 1 }],
  ["not reach, 0", v => { v.fill(1); v.currentIndex = 0 }],
  ["insert, -1", v => { v.m.insert(0, { n: 40 }); v.currentIndex = -1 }],
  ["move, 2", v => { v.m.move(0, 1, 1); v.currentIndex = 2 }],
  ["move, -1", v => { v.m.move(2, 0, 1); v.currentIndex = -1 }],
  ["remove, 3", v => { v.m.remove(0); v.currentIndex = 3 }],
  ["remove it, -1", v => { v.m.remove(3); v.currentIndex = -1 }],
  ["remove all but one, 0", v => { v.m.remove(1, v.m.count - 1); v.currentIndex = 0 }],
  ["clear", v => { v.m.clear(); }],
  ["beyond", v => { v.currentIndex = 2 }],
  ["reach", v => { v.fill(4) }] ]
 property int n: 0
 Timer { interval: 130; running: true; repeat: true; onTriggered: { if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
