import QtQuick
import QtQuick.Window

// Only a Flow and what goes from right to left puts its items back when its own size changes.
Window {
    id: root
    width: 400; height: 400; visible: true
    component B: Rectangle { width: 20; height: 10 }
    component Set: Item {
        property int dir: Qt.LeftToRight
        Row { layoutDirection: parent.dir; width: 100; height: 100; B {} B {} B {} }
        Column { width: 100; height: 100; B {} B {} B {} }
        Grid { layoutDirection: parent.dir; columns: 2; width: 100; height: 100; B {} B {} B {} }
        Grid { layoutDirection: parent.dir; columns: 2; width: 100; height: 100; flow: Grid.TopToBottom; B {} B {} B {} }
        Flow { layoutDirection: parent.dir; width: 100; height: 100; B {} B {} B {} }
        Flow { layoutDirection: parent.dir; width: 100; height: 100; flow: Flow.TopToBottom; B {} B {} B {} }
    }
    Set { id: a }
    Set { id: b; dir: Qt.RightToLeft }
    function each(f) { for (const s of [a, b]) for (const p of s.children) f(p, s) }
    function spoil() { each(p => p.children[0].x = 7) }
    function show(t) { each((p, s) => console.log(t, s === b ? "rtl" : "ltr", String(p).split("(")[0].split("_")[0], p.flow ?? "", p.children[0].x, p.children[0].y)) }
    property int at: 0
    Timer { interval: 200; running: true; repeat: true; onTriggered: {
        if (at === 0) { spoil(); each(p => p.height = 90) }
        if (at === 1) { show("height"); spoil(); each(p => p.width = 90) }
        if (at === 2) { show("width"); spoil(); each(p => p.x = 5) }
        if (at === 3) { show("x"); Qt.quit() }
        at++ } }
}
