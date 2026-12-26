import QtQuick
import QtQuick.Window
Window {
    id: w; width: 400; height: 300; visible: true
    component B: Rectangle { implicitWidth: 20; implicitHeight: 10 }
    function say(t) { console.log(t, [f, g, r, c].map(o => `${o.width}x${o.height} ${o.implicitWidth}x${o.implicitHeight} [` + Array.from(o.children).map(k => `${k.x},${k.y}`).join(" ") + "]").join("  ")) }
    Flow { id: f; width: 50; spacing: 1; B {} B { implicitWidth: 30 } B {} }
    Grid { id: g; width: 200; columns: 2; layoutDirection: Qt.RightToLeft; B {} B { implicitWidth: 30 } B {} }
    Row { id: r; width: 200; layoutDirection: Qt.RightToLeft; B {} B { implicitWidth: 30 } B {} }
    Flow { id: c; height: 15; flow: Flow.TopToBottom; B {} B { implicitWidth: 30 } B {} }
    B { id: extra }
    property bool wide: true
    Flow { id: q; width: w.wide ? 45 : undefined; B {} B {} B {} }
    property int n: -1
    property var steps: [() => { f.width = undefined; g.width = undefined; r.width = undefined; c.height = undefined }, () => { extra.parent = f }, () => { f.children[0].implicitWidth = 60 }, () => { f.width = 90; g.width = 100; r.width = 100; c.height = 25 }, () => { f.width = f.implicitWidth; g.width = 110 }, () => { f.children[0].implicitWidth = 10 }, () => { f.width = undefined; f.layoutDirection = Qt.RightToLeft }, () => { w.wide = false }, () => {}]
    Timer { interval: 200; running: true; repeat: true; onTriggered: { if (w.n >= 0) w.say(w.n); console.log(q.width, q.height); w.n++; if (w.n == w.steps.length) { Qt.quit(); return } w.steps[w.n](); w.say(" now") } }
}
