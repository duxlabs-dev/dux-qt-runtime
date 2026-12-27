import QtQuick

// What a row is told and when rows are made and end, when one change removes some and brings others.
Item {
    id: root
    width: 200; height: 200
    component M: ListModel { Component.onCompleted: fill(); function fill() { clear(); for (let i = 0; i < 12; i++) append({ n: i }) } }
    M { id: ml } M { id: mg }
    ListView { id: l; width: 40; height: 100; cacheBuffer: 0; model: ml; delegate: D { v: "l"; ListView.onAdd: root.log(v, "add", index); ListView.onRemove: root.log(v, "remove", n) } }
    GridView { id: g; x: 50; width: 100; height: 60; cellWidth: 40; cellHeight: 20; cacheBuffer: 0; model: mg; delegate: D { v: "g"; GridView.onAdd: root.log(v, "add", index); GridView.onRemove: root.log(v, "remove", n) } }
    component D: Item { property string v; required property int index; required property int n; width: 40; height: 20; Component.onCompleted: root.log(v, "made", index); Component.onDestruction: root.log(v, "unmade", n) }
    property var out: ({ l: [], g: [] })
    function log(v, ...a) { if (out) out[v].push(a.join(" ")) }
    function tell(n) { l.forceLayout(); g.forceLayout(); console.log(n, "\n  l:", out.l.join(", "), "\n  g:", out.g.join(", ")); out = { l: [], g: [] } }
    function both(n, f) { f(ml); f(mg); tell(n); for (const v of [l, g]) { const m = v.model; v.model = null; m.fill(); v.model = m } l.forceLayout(); g.forceLayout(); out = { l: [], g: [] } }
    Timer { interval: 40; running: true; onTriggered: {
        root.tell("start")
        root.both("remove", m => m.remove(1))
        root.both("remove 2", m => m.remove(1, 2))
        root.both("insert", m => m.insert(1, { n: 50 }))
        root.both("remove, insert after", m => { m.remove(1); m.insert(2, { n: 50 }) })
        root.both("remove, insert before", m => { m.remove(2); m.insert(0, { n: 50 }) })
        root.both("remove, insert there", m => { m.remove(2); m.insert(2, { n: 50 }) })
        root.both("insert, remove", m => { m.insert(1, { n: 50 }); m.remove(3) })
        root.both("move down", m => m.move(0, 3, 1))
        root.both("move up", m => m.move(3, 0, 1))
        root.both("move in", m => m.move(9, 0, 1))
        root.both("move out", m => m.move(0, 9, 1))
        root.both("move out, remove", m => { m.move(0, 9, 1); m.remove(1) })
        root.both("remove, move in", m => { m.remove(1); m.move(9, 0, 1) })
        root.both("two removes", m => { m.remove(1); m.remove(2) })
        root.both("remove last, append", m => { m.remove(11); m.append({ n: 9 }) })
        root.out = null
        Qt.quit()
    } }
}
