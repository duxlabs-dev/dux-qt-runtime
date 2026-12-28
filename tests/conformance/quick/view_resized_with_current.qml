import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 property int seconds: 9
 // A view that gets shorter or wider, with a current row at rest and on the way.
 component L: ListView { id: v; property string t; property int k: 1; property ListModel m: ListModel { } width: 100; height: 60; model: m; cacheBuffer: 0; delegate: Item { width: 100; height: 20 }
  Component.onCompleted: { for (let i = 0; i < 12; i++) m.append({ n: i }) } }
 L { id: a; t: "instant"; highlightMoveDuration: 0; highlightResizeDuration: 0 }
 L { id: b; t: "default" }
 L { id: c; t: "range"; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 0; preferredHighlightEnd: 40 }
 L { id: d; t: "strict"; highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
 L { id: e; t: "across"; orientation: ListView.Horizontal; delegate: Item { width: 40; height: 20 } }
 property var all: [a, b, c, d, e]
 property var steps: [ ["set 5", v => { v.currentIndex = 5 }], ["rest", v => { }], ["rest", v => { }], ["wider", v => { v.width = 90 }], ["rest", v => { }], ["shorter", v => { v.height = 30; v.width = 60 }], ["rest", v => { }], ["taller", v => { v.height = 60; v.width = 100 }], ["set 7", v => { v.currentIndex = 7 }], ["rest", v => { }], ["shorter", v => { v.height = 40; v.width = 50 }], ["rest", v => { }], ["next", v => { v.incrementCurrentIndex() }], ["rest", v => { }] ]
 property int n: 0
 function say() { console.log("   " + all.map(v => v.t + " " + (v === e ? v.contentX : v.contentY)).join(", ")) }
 Timer { interval: 400; running: true; repeat: true; onTriggered: { if (n && steps[n - 1][0] === "rest") say(); if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
