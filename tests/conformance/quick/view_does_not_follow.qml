import QtQuick
Window {
    id: w; width: 300; height: 300; visible: true
    component L: ListView { width: 60; height: 60; model: 12; cacheBuffer: 0; highlightFollowsCurrentItem: false; delegate: Item { width: 40; height: 20 } }
    component G: GridView { width: 100; height: 60; cellWidth: 40; cellHeight: 20; model: 24; cacheBuffer: 0; highlightFollowsCurrentItem: false; delegate: Item { width: 40; height: 20 } }
    L { id: a } L { id: b; highlight: Item { y: ListView.view.currentItem?.y ?? 0; height: 20 } } L { id: c; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 40 }
    L { id: d; highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 10; preferredHighlightEnd: 40 } L { id: e; highlightMoveDuration: 0; highlight: Item { } } L { id: f; currentIndex: 7 } G { id: g }
    L { id: i; highlight: null } G { id: j; currentIndex: 14 }
    property var all: [a, b, c, d, e, f, g, i, j]
    function say(t) { console.log(t, all.map(v => Math.round(v.contentY * 10) / 10 + "/" + v.currentIndex + "/" + (v.highlightItem ? Math.round(v.highlightItem.y) : "-")).join(" ")) }
    property int n: -1
    property var steps: [["start", () => {}],
        ["cur 6", () => all.forEach(v => v.currentIndex = 6)], ["y 100", () => all.forEach(v => v.contentY = 100)], ["cur 1", () => all.forEach(v => v.currentIndex = 1)], ["inc", () => all.forEach(v => { v.currentIndex = 9; v.currentIndex = 10 })],
        ["model 6", () => all.forEach(v => v.model = 6)], ["model 9", () => all.forEach(v => v.model = 9)], ["height", () => all.forEach(v => v.height = 30)], ["cur 5", () => all.forEach(v => { v.currentIndex = 5 })]]
    Timer { interval: 380; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.steps[w.n][0]); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } w.steps[w.n][1](); w.say(" now") } }
}
