import QtQuick
// Writes that nobody hears of come to the same as the others: of names, places, script objects and counts.
Item {
    id: r
    property int n; property real d; property string s: "5"; property var v; property var w; property bool on; property int bound: n + 1
    property alias other: box.k; property alias place: box.x; readonly property int fixed: 3
    property int heard: 0; onHeardChanged: log.push("heard" + heard)
    property var told: null; onToldChanged: log.push("told" + (told ? told.length : told))
    property var log: []
    signal up(int by); signal item(var of)
    onUp: by => { r.n += by; box.k++; r.d -= 0.5 }
    onItem: of => { of.k++; of.k += 2.5; of.s += 1; of.u++; of.x++; of.heard-- }
    component Box: Item { property int k: 1; property string s: "a"; property var u; property int heard: 1; onHeardChanged: r.log.push("box" + heard) }
    Box { id: box; width: 10; height: 10; Box { id: inner; width: 4; height: 4 } }
    Box { id: anchored; anchors.left: box.right; width: 1; height: 1 }
    Row { id: row; Box { id: first; width: 3; height: 3 } Box { id: second; width: 3; height: 3 } }
    function flush(name) { console.log(name, log.map(x => Object.is(x, -0) ? "-0" : x).join(" ")); log = [] }
    function attempt(f) { try { f(); log.push("ok") } catch (e) { log.push(e.name) } }

    Component.onCompleted: {
        // Names.
        for (let i = 0; i < 4; i++) { n = i + 0.5; d = i + 0.5; s = i; on = i & 1; log.push(n, r.d, s + 1, on, bound) } flush("names")
        for (const x of [NaN, Infinity, 3e9, -0, null, undefined, true, "7", "x", { valueOf() { n = 40; return 9 } }]) { attempt(() => { d = x }); attempt(() => { n = x }); log.push(d, n) } flush("numbers")
        attempt(() => { fixed = 4 }); attempt(() => { nowhere = 4 }); other = 5; other++; log.push(box.k, fixed); place = 7; log.push(box.x); place = 0; flush("others")
        bound = 7; n = 1; log.push(bound); { let n = 5; n = 6; log.push(n, r.n) } flush("bound")
        // Places.
        for (let i = 0; i < 3; i++) { box.x = i; inner.y = i / 2; log.push(inner.mapToItem(r, 0, 0).x, inner.mapToItem(r, 0, 0).y, anchored.x, box.childrenRect.y, r.childAt(i + 9.5, 1) === box) } flush("places")
        for (const x of [NaN, -0, undefined, "3", "x", null]) { attempt(() => { box.x = x }); log.push(box.x, anchored.x) } flush("odd places")
        first.x = 50; second.x = 60; row.forceLayout(); log.push(first.x, second.x); first.width = 5; row.forceLayout(); log.push(second.x); flush("row")
        // Script objects.
        const a = [1], b = [1, 2], o = { a: 1 }, f = () => 1
        for (const x of [a, b, b, o, f, a, [], box, null, a, 1, "t", b]) { v = x; w = v; v = o; log.push(w === x, v === o, r.w === w); told = x instanceof Array ? x : null } flush("objects")
        v = [0]; for (let i = 0; i < 2000; i++) { const last = v; v = [i, last[0]]; w = i % 100 ? w : last } gc(); log.push(v, w); for (let i = 0; i < 9000; i++) ({ i: [i] }); gc(); log.push(v, w); flush("kept")
        v = a; a.push(2); log.push(v.length); v.push(3); log.push(a.length); told = a; told = a; told = b; told = [1, 2]; flush("same")
        // Counts.
        up(2); up(3); log.push(n, box.k, d); r.n = 2147483647; up(1); log.push(r.n); flush("up")
        box.u = 1; item(box); log.push(box.k, box.s, box.u, box.x, anchored.x); box.u = "2"; item(box); log.push(box.k, box.u); box.k = Qt.binding(() => n); item(box); n = 5; log.push(box.k); flush("count")
        attempt(() => item(null)); attempt(() => item({ k: 1 })); const plain = { k: 1, s: "", u: 1, x: 1, heard: 1 }; item(plain); log.push(JSON.stringify(plain)); flush("not items")
        heard = 1; heard++; heard = 2; r.heard--; flush("heard")
        Qt.quit()
    }
}
