import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    // 0: no height, 1: 20
    property var sets: ["0110110110111011", "0011100011110000", "1000011111100001", "1010101010101010", "0000111111111111", "1111111000000000"]
    property string cur: sets[0]
    ListModel { id: m }
    ListView { id: v; width: 60; height: 60; cacheBuffer: w.buf; model: 16; delegate: Item { id: it; required property int index; width: 40; height: w.cur[index] === "1" ? 20 : 0; Component.onDestruction: w.log += "-" + index; Component.onCompleted: w.log += "+" + index } }
    readonly property int buf: 0
    property string log: ""
    function say(t) { let r = []; for (let i = 0; i < v.count; i++) { const o = v.itemAtIndex(i); if (o) r.push(i + "@" + o.y + (o.height ? "" : "z")) } console.log(t, "y", v.contentY, "h", v.contentHeight, "o", v.originY, r.join(" "), log); log = "" }
    property int n: 0
    property var ys: [5, 15, 25, 45, 65, 85, 105, 125, 160, 100, 60, 40, 20, 0]
    function next() { const k = ys.length + 1, s = Math.floor(n / k), i = n % k; if (s == sets.length) { Qt.quit(); return }
        if (i == 0) { v.model = null; cur = sets[s]; v.model = 16; v.contentY = 0; console.log("--", cur, buf) } else v.contentY = ys[i - 1];
        v.forceLayout(); say(i ? ys[i - 1] : "start"); n++ }
    Timer { interval: 5; running: true; repeat: true; onTriggered: w.next() }
}
