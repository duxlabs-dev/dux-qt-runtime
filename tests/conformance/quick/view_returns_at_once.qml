import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    component L: ListView { width: 60; height: 60; model: 5; cacheBuffer: 0; delegate: Item { width: 40; height: 20 } }
    L { id: a } L { id: b } L { id: c; highlightMoveDuration: 0 } L { id: d; boundsBehavior: Flickable.StopAtBounds }
    GridView { id: g; width: 60; height: 60; model: 10; cellWidth: 30; cellHeight: 20; delegate: Item { width: 30; height: 20 } }
    L { id: e; currentIndex: -1 }
    property var all: [a, b, c, d, g, e]
    function say(t) { console.log(t, all.map(v => Math.round(v.contentY * 10) / 10).join(" ")) }
    property int n: -1
    property var steps: [
        () => { all.forEach(v => { v.contentY = 70; v.returnToBounds() }) },
        () => { all.forEach(v => v.contentY = 70) }, () => { all.forEach(v => v.returnToBounds()) },
        () => { all.forEach(v => { v.contentY = -30; v.forceLayout?.(); v.returnToBounds() }) },
        () => { all.forEach(v => { v.contentY = -30; v.returnToBounds(); v.forceLayout?.() }) },
        () => { all.forEach(v => { v.contentY = 20; v.returnToBounds() }) },
        () => {}]
    Timer { interval: 130; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } w.steps[w.n](); w.say(" now") } }
}
