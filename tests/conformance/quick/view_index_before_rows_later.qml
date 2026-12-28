import QtQuick
import QtQml
Window {
    visible: true
    id: root
    width: 100; height: 100
    property int step: 0
    property int seconds: 12
    component L: ListView { width: 100; height: 60; onCurrentIndexChanged: console.log("  index", currentIndex); onCountChanged: console.log("  count", count); delegate: Item { width: 40; height: 20 } }
    component G: GridView { width: 100; height: 60; cellWidth: 40; cellHeight: 20; onCurrentIndexChanged: console.log("  index", currentIndex); onCountChanged: console.log("  count", count); delegate: Item { width: 40; height: 20 } }
    ListModel { id: rows }
    // All in one go, before the view looks at its rows. A frame later more come.
    property var acts: [
        ["append clear", v => { rows.append({ n: 1 }); rows.clear() }],
    ]
    property var then: [
        ["1", () => rows.append({ n: 1 })],
        ["5", () => { for (let i = 0; i < 5; i++) rows.append({ n: 1 }) }],
        ["again, 5", () => { rows.append({ n: 1 }); rows.clear(); for (let i = 0; i < 5; i++) rows.append({ n: 1 }) }],
        ["again", () => { rows.append({ n: 1 }); rows.clear() }],
    ]
    property var cases: { const all = []; for (const c of [lists, grids]) for (const i of [2, 1, -1]) for (const a of acts) for (const t of then) all.push([c, i, a, t]); return all }
    Component { id: lists; L {} }
    Component { id: grids; G {} }
    property var v
    Timer { interval: 40; running: true; repeat: true; onTriggered: {
        const c = root.cases[Math.floor(root.step / 4)]
        if (!c) return Qt.quit()
        if (root.step % 4 == 0) { rows.clear(); root.v = c[0].createObject(root.contentItem, { model: rows, currentIndex: c[1] }) }
        else if (root.step % 4 == 1) { console.log(c[0] === lists ? "list" : "grid", c[1], c[2][0]); c[2][1](root.v); root.v.forceLayout() }
        else if (root.step % 4 == 2) { console.log("  ->", root.v.currentIndex, "then", c[3][0]); c[3][1](); root.v.forceLayout() }
        else { console.log("  ->", root.v.currentIndex, root.v.count, root.v.currentItem !== null); root.v.destroy(); }
        root.step++
    } }
}
