import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    component L: ListView { width: 60; height: 50; model: 8; cacheBuffer: 0; highlightMoveDuration: 0; delegate: Item { width: 40; height: 20 } }
    L { id: a; snapMode: ListView.SnapToItem } L { id: b; snapMode: ListView.SnapOneItem } L { id: c; preferredHighlightBegin: 10; preferredHighlightEnd: 30; highlightRangeMode: ListView.StrictlyEnforceRange; currentIndex: 3 } L { id: d; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
    L { id: g; topMargin: 7; bottomMargin: 9 } L { id: h; verticalLayoutDirection: ListView.BottomToTop } L { id: e; rebound: Transition { NumberAnimation { properties: "x,y"; duration: 300 } } } L { id: k; header: Item { height: 11; width: 3 } } L { id: j; snapMode: ListView.SnapToItem; spacing: 3 }
    property var all: [a, b, c, d, g, h, e, k, j]
    function say(t) { console.log(t, all.map(v => Math.round(v.contentY * 10) / 10 + "/" + v.currentIndex).join(" ")) }
    property int n: -1
    property var ys: [300, -300, 33, 47, 8, 12, 200, -20, -170]
    Timer { interval: 130; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == ys.length) { Qt.quit(); return } all.forEach(v => { v.contentY = ys[w.n] }); w.say(" at"); all.forEach(v => { v.returnToBounds() }); w.say(" now") } }
}
