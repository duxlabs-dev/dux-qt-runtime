import QtQuick
import QtQuick.Window
Window {
    id: w; width: 300; height: 300; visible: true
    ListModel { id: m } ListModel { id: full; ListElement { t: "x" } ListElement { t: "y" } ListElement { t: "z" } }
    component L: ListView { width: 60; height: 50; model: m; cacheBuffer: 0; delegate: Item { required property int index; width: 40; height: 20 } }
    L { id: a } L { id: b; currentIndex: 1 } L { id: c; currentIndex: -1 } L { id: d }
    GridView { id: g; width: 60; height: 60; model: m; delegate: Item { width: 40; height: 20 } }
    PathView { id: p; width: 60; height: 60; model: m; delegate: Item { width: 40; height: 20 } path: Path { startX: 0; startY: 0; PathLine { x: 50; y: 50 } } }
    property var all: [a, b, c, d, g, p]
    function say(t) { console.log(t, all.map(v => v.currentIndex + (v.currentItem ? "i" : "") + "/" + v.count).join(" ")) }
    function each(f) { all.forEach(f) }
    property int n: -1
    property var steps: [
        () => each(v => { v.model = null; v.model = m }), () => m.append({ t: "c" }), () => m.clear(), () => m.append({ t: "c" }),
        () => each(v => v.model = full), () => each(v => v.model = m), () => m.clear(), () => m.append({ t: "c" }),
        () => { m.clear(); each(v => { v.model = null; v.model = m }) }, () => each(v => v.currentIndex = 0), () => m.append({ t: "c" }), () => { m.clear(); each(v => { v.model = null; v.model = m; v.currentIndex = 1 }) }, () => { m.append({ t: "c" }); m.append({ t: "c" }) },
        () => { m.clear(); each(v => { v.model = null; v.model = m; v.currentIndex = -1; v.currentIndex = 0; }) }, () => { m.append({ t: "c" }); m.append({ t: "c" }) },
        () => { m.clear(); each(v => v.model = undefined) }, () => each(v => v.model = m), () => m.append({ t: "c" }),
        () => { m.clear(); each(v => v.model = full); each(v => v.model = m) }, () => m.append({ t: "c" }), () => each(v => v.model = full), () => { m.clear(); each(v => { v.model = m; v.incrementCurrentIndex?.() }) }, () => m.append({ t: "c" }), () => {}]
    Timer { interval: 90; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } w.steps[w.n](); w.say(" now") } }
}
