import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    ListModel { id: m }
    ListView { id: v; width: 60; height: 60; cacheBuffer: 0; model: m; delegate: Item { required property int index; required property string t; property bool match: w.f === "" || t.indexOf(w.f) >= 0; width: 40; visible: match; height: match ? 20 : 0; Component.onCompleted: w.made++; Component.onDestruction: w.gone++ } }
    property string f: ""
    property int made: 0; property int gone: 0
    function say(t) { let r = []; for (let i = 0; i < v.count; i++) { const o = v.itemAtIndex(i); if (o) r.push(i + "@" + o.y + "/" + o.height) } console.log(t, "y", v.contentY, "h", v.contentHeight, "o", v.originY, "n", v.count, made, gone, r.join(" ")) }
    Component.onCompleted: { for (const t of ["ab", "bc", "cd", "ae", "bf", "cg", "ah", "bi", "cj", "ak", "bl", "cm"]) m.append({ t: t }) }
    property int n: -1
    property var steps: [
        () => { f = "c" }, () => { v.contentY = 15 }, () => { v.contentY = 0 }, () => { f = "m" }, () => { f = "" }, () => { v.contentY = 100 }, () => { f = "a" }, () => { v.contentY = 0 }, () => { f = "b"; }, () => { m.insert(0, { t: "bb" }) }, () => { m.insert(0, { t: "zz" }) }, () => { m.remove(3) }, () => { f = "nothing" }, () => { f = "" }, () => {}]
    Timer { interval: 130; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } w.steps[w.n](); w.say(" now") } }
}
