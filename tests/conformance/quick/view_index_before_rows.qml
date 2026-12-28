import QtQuick
import QtQml
Window {
    visible: true
    id: root
    width: 100; height: 100
    property int step: 0
    component L: ListView { width: 100; height: 60; onCurrentIndexChanged: console.log("  index", currentIndex); onCountChanged: console.log("  count", count); delegate: Item { width: 40; height: 20 } }
    component G: GridView { width: 100; height: 60; cellWidth: 40; cellHeight: 20; onCurrentIndexChanged: console.log("  index", currentIndex); onCountChanged: console.log("  count", count); delegate: Item { width: 40; height: 20 } }
    ListModel { id: rows }
    // All in one go, before the view looks at its rows.
    property var acts: [
        ["append clear", v => { rows.append({ n: 1 }); rows.clear() }],
        ["append remove", v => { rows.append({ n: 1 }); rows.remove(0) }],
        ["append 3 clear", v => { for (let i = 0; i < 3; i++) rows.append({ n: 1 }); rows.clear() }],
        ["append 3 remove 1", v => { for (let i = 0; i < 3; i++) rows.append({ n: 1 }); rows.remove(0) }],
        ["append 3 remove 2", v => { for (let i = 0; i < 3; i++) rows.append({ n: 1 }); rows.remove(0, 2) }],
        ["append 3", v => { for (let i = 0; i < 3; i++) rows.append({ n: 1 }) }],
        ["append 1", v => { rows.append({ n: 1 }) }],
        ["append clear append 3", v => { rows.append({ n: 1 }); rows.clear(); for (let i = 0; i < 3; i++) rows.append({ n: 1 }) }],
        ["append 3 clear append", v => { for (let i = 0; i < 3; i++) rows.append({ n: 1 }); rows.clear(); rows.append({ n: 1 }) }],
    ]
    property var cases: { const all = []; for (const c of [lists, grids]) for (const i of [2, 1, 0, -1]) for (const a of acts) all.push([c, i, a]); return all }
    Component { id: lists; L {} }
    Component { id: grids; G {} }
    property var v
    Timer { interval: 4; running: true; repeat: true; onTriggered: {
        const c = root.cases[Math.floor(root.step / 3)]
        if (!c) return Qt.quit()
        if (root.step % 3 == 0) { rows.clear(); root.v = c[0].createObject(root.contentItem, { model: rows, currentIndex: c[1] }) }
        else if (root.step % 3 == 1) { console.log(c[0] === lists ? "list" : "grid", c[1], c[2][0]); c[2][1](root.v); root.v.forceLayout() }
        else { console.log("  ->", root.v.currentIndex, root.v.count, root.v.currentItem !== null); root.v.destroy(); }
        root.step++
    } }
}
