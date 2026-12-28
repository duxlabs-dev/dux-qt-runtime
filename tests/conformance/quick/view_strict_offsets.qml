import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    component L: ListView { width: 60; height: 50; model: 8; cacheBuffer: 0; highlightMoveDuration: 0; preferredHighlightBegin: 10; preferredHighlightEnd: 30; highlightRangeMode: ListView.StrictlyEnforceRange; delegate: Item { width: 40; height: 20 } }
    L { id: a } L { id: b; spacing: 6 } L { id: c; preferredHighlightEnd: 45 } L { id: e; preferredHighlightEnd: 10 } L { id: f; verticalLayoutDirection: ListView.BottomToTop } L { id: h; snapMode: ListView.SnapToItem; header: Item { width: 4; height: 12 } }
    GridView { id: g; width: 60; height: 60; model: 14; cellWidth: 30; cellHeight: 20; delegate: Item { width: 30; height: 20 } preferredHighlightBegin: 10; preferredHighlightEnd: 30; highlightRangeMode: GridView.StrictlyEnforceRange; highlightMoveDuration: 0 }
    property var all: [a, b, c, e, f, h, g]
    function say(t) { console.log(t, all.map(v => Math.round(v.contentY * 10) / 10 + "/" + v.currentIndex + "/" + v.highlightItem?.y).join(" ")) }
    property int n: 0
    property var ys: [0, 1, 3, 8, 9, 10, 11, 13, 18, 25, 33, 47, 60, 61, 70, 82, 95, 100, 101, 112, 120, 130, 111, 99, 80, 61, 59, 33, 12, 11, 2, 0, -5, -10, -15, -30]
    Timer { interval: 20; running: true; repeat: true; onTriggered: { if (w.n >= ys.length) { Qt.quit(); return } const y = ys[w.n]; all.forEach(v => { v.contentY = v === f ? -50 - y : y }); w.say(y); w.n++ } }
}
