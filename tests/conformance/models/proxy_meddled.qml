// Handlers of a source that change the filter of a SortFilterProxyModel before it hears of the change. Rows the source no
// longer has are only counted, as they have no order of their own.
import QtQuick
import QtQml.Models
Item {
    id: root
    property var hook: null
    Component { id: listed; ListModel {} }
    Component { id: proxied; SortFilterProxyModel {} }
    Component { id: valued; ValueFilter { roleName: "k"; value: 1 } }
    Component { id: called; FunctionFilter { function filter(k: int): bool { return k === 1 } } }
    Component { id: compared; FunctionSorter { component Row: QtObject { property var n }
        function compare(a: Row, b: Row): int { return (b.n ?? 0) - (a.n ?? 0) } } }
    function shown(p) { const r = []; for (let i = 0; i < p.rowCount(); i++) r.push(p.data(p.index(i, 0), 0)); return p.rowCount() + " [" + r + "]" }
    // The hook is connected before the proxy is: Qt calls them in that order.
    function listen(m, signal) { m[signal].connect(() => { const f = root.hook; root.hook = null; if (f) f() }); return m }
    function source(count, k) { const m = listed.createObject(root); for (let i = 0; i < count; i++) m.append({ n: i, k: k ? k(i) : 1 }); return m }
    function proxy(m, f, s) {
        const p = proxied.createObject(root, { model: m })
        p.filters = [f]
        if (s) p.sorters = [s]
        return p
    }
    function during(title, p, f, act) {
        const before = p.rowCount()
        root.hook = () => { const now = p.rowCount(); f.enabled = false; console.log(title, "from", before, "in it", now) }
        act()
        console.log(title, "end", shown(p))
        f.enabled = true
        console.log(title, "on", shown(p))
        f.enabled = false
        console.log(title, "off", shown(p))
    }
    Component.onCompleted: {
        let m = listen(source(10), "rowsRemoved"), f = valued.createObject(root)
        during("remove", proxy(m, f), f, () => m.remove(0, 3))
        m = listen(source(4, i => i % 2), "rowsInserted"); f = called.createObject(root)
        during("insert", proxy(m, f), f, () => m.insert(2, [{ n: 90, k: 1 }, { n: 91, k: 0 }]))
        m = listen(proxy(source(10), valued.createObject(root)), "modelReset"); f = valued.createObject(root)
        during("reset", proxy(m, f), f, () => m.model = source(3))
        m = listen(source(6), "rowsRemoved"); f = called.createObject(root)
        during("order", proxy(m, f, compared.createObject(root)), f, () => m.remove(1, 2))
        // The new row changes again before the proxy hears of it.
        m = listen(source(4), "rowsInserted")
        const p = proxy(m, valued.createObject(root))
        root.hook = () => { m.setProperty(4, "n", 44); console.log("set in it", shown(p)) }
        m.append({ n: 4, k: 1 })
        console.log("set end", shown(p))
        Qt.quit()
    }
}
