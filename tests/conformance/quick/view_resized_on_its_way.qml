import QtQuick
Window { id: win; width: 200; height: 200; visible: true
 property int seconds: 9
 // Another size while the view is on its way to its current row.
 component L: ListView { id: v; property string t; property bool across: orientation === ListView.Horizontal; property ListModel m: ListModel { } width: 100; height: 100; model: m; cacheBuffer: 0; delegate: Item { width: 40; height: 40 }
  property int next: 0
  function later(n) { next = n; soon.start() }
  Timer { id: soon; interval: 120; onTriggered: v.size(v.next) }
  function size(n) { if (across) width = n; else height = n }
  Component.onCompleted: { for (let i = 0; i < 12; i++) m.append({ n: i }) } }
 L { id: a; t: "down" }
 L { id: b; t: "across"; orientation: ListView.Horizontal }
 L { id: c; t: "slow"; highlightMoveDuration: 400 }
 property var all: [a, b, c]
 property var steps: [ ["set 5", v => { v.currentIndex = 5; v.later(90) }], ["rest", v => { }], ["rest", v => { }], ["set 9", v => { v.currentIndex = 9; v.later(120) }], ["rest", v => { }], ["rest", v => { }], ["set 1", v => { v.currentIndex = 1; v.later(70) }], ["rest", v => { }], ["rest", v => { }], ["50", v => { v.size(50) }], ["rest", v => { }] ]
 property int n: 0
 function say() { console.log("   " + all.map(v => v.t + " " + Math.round(v.across ? v.contentX : v.contentY)).join(", ")) }
 Timer { interval: 330; running: true; repeat: true; onTriggered: { if (n && steps[n - 1][0] === "rest" && (n === steps.length || steps[n - 2][0] === "rest")) say(); if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
