import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 // Rows filtered away have no height.
 component L: ListView { id: v; property string t; property int start: 8; property ListModel m: ListModel { } width: 100; height: 60; model: m; cacheBuffer: 0; highlightMoveDuration: 0; highlightResizeDuration: 0
  delegate: Item { required property int index; required property int n; width: 100; height: n % 4 ? 20 : 0 }
  function row(n) { return { n: n } }
  Component.onCompleted: { for (let i = 0; i < start; i++) m.append({ n: i }) } }
 L { id: a; t: "a" }
 L { id: b; t: "b"; currentIndex: -1 }
 L { id: c; t: "c"; spacing: 5 }
 L { id: d; t: "d"; header: Item { width: 10; height: 10 } }
 L { id: e; t: "e"; currentIndex: 3 }
 property var all: [a, b, c, d, e]
 property var steps: [ ["insert 0", v => v.m.insert(0, v.row(9))], ["insert hidden 0", v => v.m.insert(0, v.row(12))], ["insert 0", v => v.m.insert(0, v.row(9))], ["hidden, shown", v => { v.m.insert(0, v.row(16)); v.m.insert(1, v.row(17)) }], ["move 3 0", v => v.m.move(3, 0, 1)], ["move 0 3", v => v.m.move(0, 3, 1)], ["remove 0", v => v.m.remove(0)], ["remove 0", v => v.m.remove(0)], ["hide 0", v => v.m.setProperty(0, "n", 4)], ["insert 1", v => v.m.insert(1, v.row(9))], ["show 0", v => v.m.setProperty(0, "n", 5)], ["to 30", v => { v.contentY = 30 }], ["insert 0", v => v.m.insert(0, v.row(9))], ["insert 2", v => v.m.insert(2, v.row(9))], ["remove 1", v => v.m.remove(1)], ["to start", v => v.positionViewAtBeginning()], ["hide all but 1", v => { for (let i = 0; i < v.m.count; i++) if (i !== 1) v.m.setProperty(i, "n", 0) }], ["show all", v => { for (let i = 0; i < v.m.count; i++) v.m.setProperty(i, "n", i + 1) }] ]
 property int n: 0
 function say(s) { console.log("  " + s); for (const v of all) { const r = []; for (let i = 0; i < v.count; i++) { const o = v.itemAtIndex(i); if (o && o.height && o.y + o.height > v.contentY && o.y < v.contentY + v.height) r.push(o.n + "@" + (o.y - v.contentY)) } console.log("   ", v.t, v.contentY - v.originY, v.currentIndex, v.highlightItem && v.itemAtIndex(v.currentIndex) ? v.highlightItem.y - v.contentY : "", r.join(" ")) } }
 Timer { interval: 130; running: true; repeat: true; onTriggered: { if (n) say("later"); if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
