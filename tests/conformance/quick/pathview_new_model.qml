import QtQuick
// Another model begins with its first row, wherever the view is or goes.
Window { id: win; width: 100; height: 100; visible: true
 component P: PathView { id: p; property string t; width: 100; height: 100; path: Path { PathLine { x: 100 } } delegate: Item { } model: 4
  onModelChanged: console.log("  model", t, currentIndex, offset); onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? 1 : "none") }
 P { id: a; t: "a"; highlightMoveDuration: 1 }
 P { id: b; t: "b"; highlightMoveDuration: 1; highlightRangeMode: PathView.NoHighlightRange }
 P { id: c; t: "c"; highlightMoveDuration: 1; highlightRangeMode: PathView.ApplyRange }
 P { id: d; t: "d"; }
 P { id: e; t: "e"; highlightRangeMode: PathView.NoHighlightRange }
 property var all: [a, b, c, d, e]
 property var steps: [ ["2", v => { v.currentIndex = 2 }], ["", v => { }], ["six", v => { v.model = 6 }], ["", v => { }], ["5", v => { v.currentIndex = 5 }], ["three", v => { v.model = 3 }], ["1, five", v => { v.currentIndex = 1; v.model = 5 }], ["offset 2.5", v => { v.offset = 2.5 }], ["four", v => { v.model = 4 }], ["offset 3", v => { v.offset = 3 }], ["null", v => { v.model = null }], ["3", v => { v.currentIndex = 3 }], ["seven", v => { v.model = 7 }], ["", v => { }], ["2, null, 5", v => { v.currentIndex = 2; v.model = null; v.model = 5 }], ["", v => { }] ]
 property int n: 0
 Timer { interval: 180; running: true; repeat: true; onTriggered: { if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) { s[1](v); console.log("  =", v.t, v.currentIndex, "") } } }
}
