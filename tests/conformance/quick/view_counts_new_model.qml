import QtQuick
// A ListView and a GridView tell of their count for each model, also when it is the same; a PathView only when it differs.
Window { id: win; width: 100; height: 100; visible: true
 ListModel { id: two; ListElement { n: 50 } ListElement { n: 51 } }
 ListModel { id: too; ListElement { n: 60 } ListElement { n: 61 } }
 ListModel { id: three; ListElement { n: 70 } ListElement { n: 71 } ListElement { n: 72 } }
 ListModel { id: none }
 component L: ListView { id: v; property string t; width: 100; height: 100; cacheBuffer: 0
  delegate: Item { width: 100; height: 25 }
  onModelChanged: console.log("  model", t); onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? 1 : "none") }
 L { id: a; t: "a"; model: two }
 L { id: b; t: "b"; currentIndex: -1; model: two }
 GridView { id: g; property string t: "g"; width: 100; height: 100; delegate: Item { } model: two
  onModelChanged: console.log("  model", t); onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? 1 : "none") }
 PathView { id: p; property string t: "p"; width: 100; height: 100; path: Path { PathLine { x: 100 } } delegate: Item { } model: two
  onModelChanged: console.log("  model", t); onCountChanged: console.log("  count", t, count); onCurrentIndexChanged: console.log("  index", t, currentIndex); onCurrentItemChanged: console.log("  item", t, currentItem ? 1 : "none") }
 property var all: [a, b, g, p]
 property var steps: [
  ["same count", v => { v.model = too }], ["and back", v => { v.model = two }], ["three", v => { v.model = three }], ["none", v => { v.model = none }], ["null", v => { v.model = null }], ["none", v => { v.model = none }], ["two", v => { v.model = two }],
  ["2", v => { v.model = 2 }], ["[..]", v => { v.model = [1, 2] }], ["another", v => { v.model = [1, 3] }], ["four", v => { v.model = 4 }], ["null", v => { v.model = null }], ["four", v => { v.model = 4 }], ["two", v => { v.model = two }],
  ["remove, too", v => { if (v === a) two.remove(0); v.model = too }], ["one", v => { v.model = two }], ["last", v => { v.currentIndex = 1; v.model = three }] ]
 property int n: 0
 Timer { interval: 130; running: true; repeat: true; onTriggered: { if (n === steps.length) { Qt.quit(); return } const s = steps[n++]; console.log("-- " + s[0]); for (const v of all) s[1](v); console.log("  .") } }
}
