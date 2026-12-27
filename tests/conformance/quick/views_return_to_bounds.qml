import QtQuick
Window { id: win; width: 200; height: 200; visible: true
 component D: Item { width: 40; height: 20 }
 component L: ListView { width: 100; height: 100; model: 6; delegate: D { } }
 Flickable { id: f; width: 100; height: 100; contentHeight: 120; contentWidth: 100 }
 L { id: plain }
 L { id: snaps; snapMode: ListView.SnapToItem }
 L { id: ranged; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 20; preferredHighlightEnd: 60 }
 L { id: rebounds; rebound: Transition { NumberAnimation { properties: "x,y"; duration: 100 } } }
 GridView { id: grid; width: 100; height: 100; cellWidth: 40; cellHeight: 20; model: 12; delegate: D { } }
 L { id: across; orientation: ListView.Horizontal }
 L { id: long; property real last; model: 60 }
 property var all: [f, plain, snaps, ranged, rebounds, grid]
 function say(what) { console.log(what, all.map(v => v.contentY).join(" "), across.contentX) }
 function put(y, x) { all.forEach(v => v.contentY = y); across.contentX = x }
 function back() { all.forEach(v => v.returnToBounds()); across.returnToBounds() }
 property var steps: [
  () => { put(60, 300); say("beyond the end"); back(); say("back") },
  () => { put(60, 300) },
  () => { say("a while later"); back(); say("back") },
  () => { put(-30, -30); back(); say("before the start") },
  () => { put(60, 300); back(); put(70, 310); back(); say("twice") },
  () => { put(9, 9); back(); say("inside") },
  () => { say("a while later"); plain.contentX = 40; plain.returnToBounds(); console.log("the other way", plain.contentX) },
  () => { long.flick(0, -1000) },
  () => { console.log("flicked", long.moving, long.contentY > 0); long.returnToBounds(); long.last = long.contentY; console.log("still", long.moving, long.flicking) },
  () => { console.log("stopped", long.contentY - long.last < 5, long.moving) } ]
 Timer { interval: 100; running: true; repeat: true; onTriggered: { const s = win.steps.shift(); if (s) s(); else Qt.quit() } }
}
