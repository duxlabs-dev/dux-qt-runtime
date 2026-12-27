import QtQuick
import "library_functions/Tools.js" as Tools

Item {
    id: root
    objectName: "root"
    width: 10

    property real size: 21
    property string icon: ""
    property color tint: "red"
    property url link: "file:///a.svg"
    readonly property real bound: Tools.stepped(size)
    readonly property real loaded: Tools.load(icon, size, 2)
    readonly property var parsed: Tools.parse(icon)
    readonly property real failing: Tools.outer(icon.length > 3 ? null : undefined)
    readonly property string named: Tools.name(root)
    onBoundChanged: console.log("bound", bound)
    onLoadedChanged: console.log("loaded", loaded)
    onNamedChanged: console.log("named", named)

    function round(w, h) { return Tools.round(w, h, 0.5) + Tools.round(w, h) }
    function fail(v) { return Tools.outer(v) }
    function lost() { return Tools.unknown() }
    function none() { return Tools.nothing(1) }
    function ask() { return Tools.ask() + Tools.answer() }
    function texts(v) { return Tools.strings(v) }
    function kinds(v) { return Tools.kind(v) }
    function own() { return Tools.own() }
    function given() { return Tools.first(1, 2, 3) }
    function resize(w) { return Tools.set(root, w) }
    function rename(t) { return Tools.relabel(t) + " " + Tools.counted() }
    function count() { return Tools.count() + Tools.count() }
    function label() { return Tools.label + Tools.calls }

    Component.onCompleted: {
        for (let i = 0; i < 12; i++) {
            root.size += 3
            console.log(round(i, 7), Tools.corner("s"), Tools.corner("x"), Tools.factorial(i), Tools.even(i))
        }
        for (const text of ["svg:a", "image://icon/x", "b.svg?rev=1", "", "c.png#d"]) {
            icon = text
            console.log(JSON.stringify(parsed), loaded)
        }
        console.log(count(), rename("second"), label())
        Tools.label = "third"
        console.log(rename("fourth"), label())
        for (const v of [undefined, null, true, 1.5, -0, "s", 1e21, tint, link])
            console.log(texts(v), kinds(v))
        console.log(texts([1, [2, 3]]), texts({}), kinds(() => 1).startsWith("function"))
        console.log(Tools.guarded(null), "|", Tools.guarded({}), "|", Tools.guarded({ missing: { part: 3 } }))
        for (const f of [() => fail(undefined), () => fail({}), lost, none, () => texts(Symbol("x"))]) {
            try {
                console.log(f())
            } catch (e) {
                console.log(e.name, e.message)
            }
        }
        try { Tools.outer(1) } catch (e) { console.log(e.stack, e.lineNumber) }
        console.log(Tools.trail(1))
        console.log(own(), given(), resize(33), named, Tools.local(3), Tools.twice(x => x + 1, 5))
        console.log(ask(), Tools.useChanged())
        Tools.changed = () => 6
        console.log(ask(), Tools.useChanged())
        Tools.answer = () => 2
        console.log(ask(), Tools.useChanged(), Tools.stepped(3))
        size = 100
        icon = "last"
        Qt.quit()
    }
}
