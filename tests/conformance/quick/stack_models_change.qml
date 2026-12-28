import QtQuick
import QtQuick.Window
import QtQuick.Layouts
Window {
    id: w; width: 200; height: 200; visible: true
    component P: Rectangle { implicitWidth: 20; implicitHeight: 20 }
    component S: StackLayout { objectName: "s"; onCurrentIndexChanged: if (w.n >= 0) console.log(objectName, "index", currentIndex, count); onCountChanged: if (w.n >= 0) console.log(objectName, "count", currentIndex, count) }
    ListModel { id: m; ListElement { t: "a" } ListElement { t: "b" } ListElement { t: "c" } }
    S { id: a; objectName: "a"; Repeater { id: r; model: 3; P {} } }
    S { id: b; objectName: "b"; currentIndex: 1; Repeater { id: q; model: 3; P {} } }
    S { id: c; objectName: "c"; currentIndex: 2; P { id: p } Repeater { id: u; model: m; P {} } }
    S { id: d; objectName: "d"; visible: false; currentIndex: 1; Repeater { id: v; model: m; P {} } }
    function say(t) { console.log(t, a.currentIndex, a.count, b.currentIndex, b.count, c.currentIndex, c.count, d.currentIndex, d.count) }
    property int n: -1
    property var steps: [
        () => { r.model = 0; q.model = 0 }, () => { r.model = 2; q.model = 2 }, () => { a.currentIndex = 1; q.model = 4 }, () => { r.model = 3; q.model = 1 }, () => { a.currentIndex = 2; r.model = [1, 2] },
        () => { m.clear() }, () => { m.append({ t: "z" }) }, () => { m.append({ t: "z" }) }, () => { r.model = []; m.remove(0) }, () => { p.destroy() }, () => { m.clear() }, () => { a.currentIndex = -1; r.model = 2 }, () => {}]
    Timer { interval: 200; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } try { w.steps[w.n]() } catch (e) { console.log(e) } w.say(" now") } }
}
