import QtQuick
// A row that comes back into sight is elsewhere than the guess from other rows. Its highlight goes there too.
Window { id: win; width: 100; height: 100; visible: true
 component L: ListView { id: v; property string t; property ListModel m: ListModel { } width: 100; height: 60; model: m; cacheBuffer: 0
  delegate: Item { required property int index; required property int n; width: 100; height: 20 + n % 3 * 5 }
  highlight: Item { }
  Component.onCompleted: { for (let i = 0; i < 30; i++) m.append({ n: i }) } }
 L { id: a; t: "a"; highlightMoveDuration: 0; highlightResizeDuration: 0 }
 L { id: b; t: "b" }
 L { id: d; t: "d"; currentIndex: 3; highlightMoveDuration: 0 }
 L { id: current; t: "current"; highlightMoveDuration: 0 }
 property var all: [a, b, d, current]
 property var steps: [ ["end", v => { v.positionViewAtEnd() }], ["near", v => { v.contentY = v.originY + 60 }], ["start", v => { v.contentY = v.originY }], ["wait", v => { }], ["far", v => { v.contentY = 500 }], ["near", v => { v.contentY = v.originY + 40 }], ["start", v => { v.contentY = v.originY }], ["wait", v => { }], ["at 20", v => { v.positionViewAtIndex(20, ListView.Center) }], ["at 2", v => { v.positionViewAtIndex(2, ListView.Center) }], ["wait", v => { }], ["end", v => { v.positionViewAtEnd() }], ["start", v => { v.positionViewAtBeginning() }], ["wait", v => { }] ]
 property int n: 0
 function say(s) { console.log("  " + s, all.map(v => { const o = v.itemAtIndex(v.currentIndex); return v.t + (v === current ? " " + v.currentIndex : "") + (o ? " " + (v.highlightItem.y - o.y) + "+" + v.highlightItem.height : " away") }).join(", ")) }
 Timer { interval: 90; running: true; repeat: true; onTriggered: { if (!n) current.currentIndex = 3; if (n === steps.length * 2) { Qt.quit(); return } if (n % 2) { say("later"); n++; return } const s = steps[n++ / 2]; console.log("-- " + s[0]); for (const v of all) s[1](v) } }
}
