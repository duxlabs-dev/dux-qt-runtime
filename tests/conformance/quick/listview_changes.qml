import QtQuick
import QtQuick.Window
Window {
    id: win
    width: 200; height: 200; visible: true
    property var all: []
    property int seed: 1
    function rnd(n) { seed = (seed * 1103515245 + 12345) % 2147483648; return Math.floor(seed / 65536) % n }
    // As ScriptModel takes in a new list.
    function update(m, to) {
        let at = 0, from = 0
        const row = v => ({ v }), has = (list, start, v) => list.indexOf(v, start) >= 0
        for (;;) {
            const now = []; for (let i = 0; i < m.count; i++) now.push(m.get(i).v)
            while (from < to.length && at < now.length && to[from] == now[at]) { at++; from++ }
            if (from == to.length) { if (at < now.length) m.remove(at, now.length - at); break }
            if (at == now.length) { m.append(to.slice(from).map(row)); break }
            const old = now.indexOf(to[from], at)
            if (old >= 0 && !has(to, from, now[at])) { let n = 0; while (at + n < now.length && !has(to, from, now[at + n])) n++; m.remove(at, n) }
            else if (old >= 0) { let n = 0; while (old + n < now.length && from + n < to.length && now[old + n] == to[from + n]) n++; m.move(old, at, n); at += n; from += n }
            else { let n = 0; while (from + n < to.length && !has(now, at, to[from + n])) n++; for (let i = 0; i < n; i++) m.insert(at + i, row(to[from + i])); at += n; from += n }
        }
    }
    readonly property var kinds: ({
        filter: l => l.filter(() => rnd(3) > 0), few: l => l.filter(() => rnd(5) == 0), wider: l => { const r = []; for (let i = 0; i < 24; i++) if (l.includes(i) || rnd(2)) r.push(i); return r },
        turn: l => l.slice().reverse(), mix: l => { const r = l.slice(); for (let i = r.length - 1; i > 0; i--) { const k = rnd(i + 1); [r[i], r[k]] = [r[k], r[i]] } return r },
        other: l => l.map(v => v + 100), most: l => l.map(v => rnd(4) ? v + 100 : v), first: l => [l[rnd(l.length)]].concat(l).filter((v, i, a) => a.indexOf(v) == i),
        front: l => [200, 201].concat(l), one: l => l.filter((v, i) => i != 2), search: l => l.filter(() => rnd(2)).concat([300, 301, 302]).concat(l.slice(0, 2)).filter((v, i, a) => a.indexOf(v) == i) })
    Component { id: row; Item { required property int index; required property int v; property var l: ListView.view; width: 40; height: l.tall ? 20 + v % 3 * 5 : 20
            ListView.onAdd: l.log += " +" + v; ListView.onRemove: l.log += " -" + v; } }
    Component { id: lv; ListView { property bool tall; property string t; property string log; width: 100; height: 70; cacheBuffer: 0; model: ListModel { } highlightMoveDuration: 0; highlightResizeDuration: 0; delegate: row
        onCurrentIndexChanged: log += " i" + currentIndex; onCountChanged: log += " n" + count } }
    property var todo: new Map()
    function show(v) { let rows = ""; for (let i = 0; i < v.count; i++) { const r = v.itemAtIndex(i); if (r) rows += " " + r.v + "@" + r.y } return v.contentY + " o" + v.originY + " h" + v.contentHeight + " i" + v.currentIndex + (v.currentItem ? "" : "none") + rows }
    Component.onCompleted: {
        for (const tall of [false, true]) for (const k in kinds) for (const from of ["top", "y 30", "end", "cur 5"]) {
            if (k == "mix" || tall && (k == "search" || k == "few") || from == "cur 5" && ["other", "turn", "wider", "most", "mix", "search"].includes(k)) continue
            const v = lv.createObject(contentItem, { t: (tall ? "t " : "l ") + k + "," + from, tall })
            const l = []; for (let i = 0; i < 24; i++) if (i % 2) l.push(i)
            v.model.append(l.map(x => ({ v: x }))); all.push(v)
            const a = kinds[k](l), b = kinds[k](a.length ? a : l); todo.set(v, [a, b])
        }
    }
    property int step: 0
    Timer { interval: 150; running: true; repeat: true; onTriggered: { step++
        for (const v of win.all) {
            const from = v.t.split(",")[1].split(" ")
            if (step == 1) { if (from[0] == "y") v.contentY = Number(from[1]); if (from[0] == "end") v.positionViewAtEnd(); if (from[0] == "cur") v.currentIndex = Number(from[1]) }
            else if (step == 2) { v.log = ""; win.update(v.model, win.todo.get(v)[0]) }
            else if (step == 3) { console.log(v.t + " A:" + v.log, "=", win.show(v)); v.log = ""; win.update(v.model, win.todo.get(v)[1]) }
            else if (step == 4) { console.log(v.t + " B:" + v.log, "=", win.show(v)); v.model = null }
        }
        if (step == 5) Qt.quit()
    } }
}
