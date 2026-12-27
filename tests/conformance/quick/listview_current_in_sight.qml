import QtQuick
// The current row of a list is in sight as a whole after the next frame, whatever its height. A list that snaps begins at its margin.
Window { id: win; width: 100; height: 100; visible: true
 component L: ListView { id: v; property string t; property ListModel m: ListModel { } width: 100; height: 30; model: m; cacheBuffer: 0; highlightMoveDuration: 0; highlightResizeDuration: 0
  delegate: Item { required property int index; required property int n; width: 100; height: 20 + n % 3 * 5 }
  function add(n) { for (let i = 0; i < n; i++) m.append({ n: m.count }) }
  Component.onCompleted: add(5) }
 component S: L { height: 60; snapMode: ListView.SnapToItem; topMargin: 5 }
 L { id: a; t: "plain" }
 L { id: b; t: "add,set" }
 L { id: c; t: "set,add" }
 L { id: d; t: "add,set,add" }
 L { id: e; t: "add,set,lay"; }
 S { id: s1; t: "snap" }
 S { id: s2; t: "snap 9"; currentIndex: 9 }
 S { id: s3; t: "snap -1"; currentIndex: -1 }
 S { id: s4; t: "one 9"; currentIndex: 9; snapMode: ListView.SnapOneItem }
 property var all: [a, b, c, d, e, s1, s2, s3, s4]
 function go(v, i) { const adds = v.t.split(","); if (v.snapMode !== ListView.NoSnap) { if (i % 2) v.add(1); return } if (v === a) { v.currentIndex = i; return } for (const x of adds) x === "add" ? v.add(1) : x === "set" ? v.currentIndex = i : v.forceLayout() }
 property var steps: [3, 0, 4, 7, 2, 8, 1, 9, 5]
 property int n: 0
 function say(s) { console.log("  " + s, all.map(v => { const o = v.itemAtIndex(v.currentIndex); return v.t + " " + (v.currentIndex > v.count || v.t[1] === "n" ? v.contentY : o ? (o.y - v.contentY) + "+" + o.height + (v.highlightItem.y === o.y ? "" : "!") : "away") }).join("; ")) }
 Timer { interval: 130; running: true; repeat: true; onTriggered: { say("later"); if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s); for (const v of all) go(v, s) } }
}
