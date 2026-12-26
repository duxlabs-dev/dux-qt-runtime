import QtQuick

// What code still learns from an object that it keeps after its end.
Item {
    id: root
    property var kept
    property var other
    property QtObject typed
    Component {
        id: entry
        Item {
            property string name: "a"
            signal rang(int n)
            function twice(n) { return 2 * n }
            Item { objectName: "inner" }
        }
    }
    Component { id: named; QtObject { function toString() { return "mine" } } }
    function attempt(what, f) {
        try { console.log(what, f()) }
        catch (e) { console.log(what, "throws", e.toString()) }
    }
    Component.onCompleted: {
        kept = [entry.createObject(root), named.createObject(root)]
        other = kept[0]
        kept.push(kept[0].children[0])
        kept[0].destroy()
        kept[1].destroy()
    }
    Timer {
        interval: 50
        running: true
        onTriggered: {
            const [o, n, inner] = root.kept
            attempt("text", () => String(o))
            attempt("template", () => `${o} ${n}`)
            attempt("inner", () => String(inner))
            attempt("typeof", () => typeof o)
            attempt("truthy", () => !!o)
            attempt("null", () => o == null)
            attempt("strict", () => o === null)
            attempt("same", () => o === root.other)
            attempt("in", () => "name" in o)
            attempt("not in", () => "nothing" in o)
            attempt("keys", () => Object.keys(o).length > 0)
            attempt("signal", () => o.rang)
            attempt("call", () => o.twice(2))
            attempt("destroy", () => o.destroy())
            attempt("toString", () => o.toString())
            attempt("json", () => JSON.stringify([1, "b"].concat(o === undefined)))
            attempt("typed", () => { root.typed = o; return root.typed })
            attempt("map", () => { const m = new Map(); m.set(o, 1); return m.get(root.other) })
            attempt("parent", () => { const i = entry.createObject(o); return i.parent })
            Qt.quit()
        }
    }
}
