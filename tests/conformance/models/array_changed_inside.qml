import QtQuick
import QtQml.Models
Item {
    id: root
    width: 100; height: 100
    property var log: []
    component Row: Item { required property var modelData; required property int index; width: 10; height: 10
        property string was: root.show(modelData)
        Component.onCompleted: root.log.push("+" + index)
        Component.onDestruction: root.log.push("-" + index)
        onModelDataChanged: root.log.push("m" + index) }
    component Thing: QtObject { required property var modelData; required property int index
        property string was: root.show(modelData)
        Component.onCompleted: root.log.push("+" + index)
        Component.onDestruction: root.log.push("-" + index)
        onModelDataChanged: root.log.push("m" + index) }
    function show(v) { try { return JSON.stringify(v) ?? String(v) } catch (e) { return "err" } }
    QtObject { id: qa; property int a: 1; property var in_: ({ x: 1 }) }
    QtObject { id: qb; property int a: 2 }
    ListView { id: lv; anchors.fill: parent; delegate: Row {} cacheBuffer: 0 }
    Repeater { id: rp; delegate: Row {} }
    Instantiator { id: ins; delegate: Thing {} }
    component PathRow: Item { required property var modelData; required property int index; width: 10; height: 10
        property string was: root.show(modelData)
        Component.onCompleted: root.log.push("+" + index)
        Component.onDestruction: root.log.push("-" + index) }
    PathView { id: pv; anchors.fill: parent; path: Path { startX: 0; startY: 0; PathLine { x: 100; y: 0 } } delegate: PathRow {} }
    DelegateModel { id: dm; delegate: Row {} }
    ListView { id: lm; anchors.fill: parent; cacheBuffer: 0; model: dm }
    property var views: [["path", pv], ["delegates", dm], ["list", lv], ["rep", rp], ["inst", ins]]
    function at(v, i) { if (v === dm) return lm.itemAtIndex(i); return v.itemAtIndex ? v.itemAtIndex(i) : v.itemAt ? v.itemAt(i) : v.objectAt(i) }
    function state(v) { let s = []; for (let i = 0; i < v.count; i++) { const o = at(v, i); s.push(o ? show(o.modelData) + "|" + o.was : "none") } return s.join(" ") }
    function run(name, make, change) {
        for (const [n, v] of views) {
            const l = make()
            v.model = l
            if (v.forceLayout) v.forceLayout(); if (v === dm) lm.forceLayout()
            root.log = []
            const next = change(l)
            const held = v.model
            v.model = next
            if (v.forceLayout) v.forceLayout(); if (v === dm) lm.forceLayout()
            console.log(name, n, "log", root.log.sort().join(","), "now", state(v), "same", v.model === held)
        }
    }
    function objs() { return [{ a: 1, n: { x: 1 } }, { a: 2, n: { x: 2 } }] }
    Component.onCompleted: {
        run("same array", objs, l => l)
        run("same array, field changed", objs, l => { l[0].a = 9; return l })
        run("same array, pushed", objs, l => { l.push({ a: 3 }); return l })
        run("same array, entry replaced", objs, l => { l[1] = { a: 7 }; return l })
        run("copy unchanged", objs, l => [...l])
        run("copy, field changed", objs, l => { l[0].a = 9; return [...l] })
        run("copy, last changed", objs, l => { l[1].a = 9; return [...l] })
        run("copy, set to same value", objs, l => { l[0].a = 1; return [...l] })
        run("copy, changed and back", objs, l => { l[0].a = 5; l[0].a = 1; return [...l] })
        run("copy, field added", objs, l => { l[0].b = 1; return [...l] })
        run("copy, field added undefined", objs, l => { l[0].b = undefined; return [...l] })
        run("copy, field deleted", objs, l => { delete l[0].a; return [...l] })
        run("copy, field order", objs, l => { delete l[0].a; l[0].a = 1; return [...l] })
        run("copy, nested changed", objs, l => { l[0].n.x = 9; return [...l] })
        run("copy, nested replaced equal", objs, l => { l[0].n = { x: 1 }; return [...l] })
        run("equal new objects", objs, l => objs())
        run("copy, number to string", objs, l => { l[0].a = "1"; return [...l] })
        run("copy, 1 to true", objs, l => { l[0].a = true; return [...l] })
        run("copy, other order", objs, l => [l[1], l[0]])
        run("copy, one more", objs, l => [...l, { a: 3 }])
        run("copy, one more and changed", objs, l => { l[0].a = 9; return [...l, { a: 3 }] })
        run("copy, one less", objs, l => [l[0]])
        run("numbers", () => [1, 2], l => [1, 2])
        run("numbers and strings", () => [1, 2], l => ["1", 2])
        run("int and real", () => [1, 2], l => [1, 2.5])
        run("strings", () => ["a", "b"], l => ["a", "b"])
        run("strings changed", () => ["a", "b"], l => ["a", "c"])
        run("arrays", () => [[1, 2], [3]], l => { l[0].push(5); return [...l] })
        run("arrays unchanged", () => [[1, 2], [3]], l => [...l])
        run("dates", () => [new Date(5), new Date(6)], l => { l[0].setTime(77); return [...l] })
        run("dates unchanged", () => [new Date(5), new Date(6)], l => [...l])
        run("nan", () => [{ a: NaN }], l => [...l])
        run("nan alone", () => [NaN], l => [...l])
        run("function field", () => [{ a: 1, f() { return 1 } }], l => [...l])
        run("function field changed", () => [{ a: 1, f() { return 1 } }], l => { l[0].a = 2; return [...l] })
        run("function field replaced", () => [{ a: 1, f() { return 1 } }], l => { l[0].f = () => 2; return [...l] })
        run("undefined null", () => [undefined, null], l => [...l])
        run("null to undefined", () => [null], l => [undefined])
        run("cyclic", () => { const o = { a: 1 }; o.me = o; return [o] }, l => [...l])
        run("map", () => [new Map([[1, 2]])], l => { l[0].set(1, 3); return [...l] })
        class P { constructor() { this.a = 1 } get b() { return this.a } }
        run("class", () => [new P], l => [...l])
        run("class changed", () => [new P], l => { l[0].a = 4; return [...l] })
        run("proto changed", () => [Object.create({ a: 1 })], l => { Object.getPrototypeOf(l[0]).a = 2; return [...l] })
        run("hidden field", () => [Object.defineProperty({ a: 1 }, "h", { value: 1, writable: true, enumerable: false })], l => { l[0].h = 2; return [...l] })
        run("symbol field", () => [{ a: 1 }], l => { l[0][Symbol("s")] = 2; return [...l] })
        qa.a = 1
        run("qobjects", () => [qa, qb], l => [...l])
        run("qobject changed", () => [qa, qb], l => { qa.a++; return [...l] })
        run("qobjects swapped", () => [qa, qb], l => [qb, qa])
        run("qobject in object", () => [{ q: qa }], l => { qa.a++; return [...l] })
        run("qobject var field", () => [qa], l => { qa.in_.x++; return [...l] })
        run("points", () => [Qt.point(1, 2)], l => [Qt.point(1, 2)])
        run("point in object", () => [{ p: Qt.point(1, 2) }], l => { l[0].p.x = 4; return [...l] })
        run("url", () => [{ p: Qt.url("a:b") }], l => [...l])
        run("empty", () => [], l => [])
        run("array then number", () => [0, 1], l => 2)
        run("number same", () => 2, l => 2)
        Qt.quit()
    }
}
