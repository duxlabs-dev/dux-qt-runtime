// FunctionFilter and FunctionSorter: parameters named after roles, objects with roles as properties, and what is wrong.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src
        ListElement { n: 3; ok: true; name: "pear" }
        ListElement { n: 10; ok: false; name: "Apple" }
        ListElement { n: 2; ok: true; name: "fig" }
        ListElement { n: 7; ok: true; name: "banana" }
        ListElement { n: 1; ok: false; name: "apple" }
    }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0)); return r.join() }
    component D: QtObject { property int n; property string name }
    component Z: QtObject { property string name; property string zip: "z" }
    property int least: 2
    SortFilterProxyModel { id: a; model: src; filters: FunctionFilter { id: ff; function filter(name: string, n: int): bool { return n > root.least && name != "banana" } } }
    SortFilterProxyModel { id: b; model: src; filters: FunctionFilter { function filter(data: D): bool { return data.n > 2 } } }
    SortFilterProxyModel { id: c; model: src; filters: FunctionFilter { function filter(n: int, zz: int): bool { return n > 2 } } }
    SortFilterProxyModel { id: d; model: src; filters: FunctionFilter { } }
    SortFilterProxyModel { id: e; model: src; filters: FunctionFilter { function filter(): bool { return false } } }
    SortFilterProxyModel { id: f; model: src; filters: FunctionFilter { function filter(n: int): int { return n - 2 } } }
    SortFilterProxyModel { id: g; model: src; sorters: FunctionSorter { id: gs; function compare(l: D, r: D): int { return l.n - r.n } } }
    SortFilterProxyModel { id: h; model: src; sorters: FunctionSorter { function compare(l, r) { return l.n - r.n } } }
    SortFilterProxyModel { id: i; model: src; sorters: FunctionSorter { function sort(l: D, r: D): int { return r.n - l.n } } }
    SortFilterProxyModel { id: j; model: src; sorters: FunctionSorter { } }
    SortFilterProxyModel { id: k; model: src; sorters: FunctionSorter { function compare(l: D): int { return 0 } } }
    SortFilterProxyModel { id: l; model: src; filters: FunctionFilter { function filter(name: int, ok: string): bool { console.log(ok); return true } } }
    SortFilterProxyModel { id: m; model: src; filters: FunctionFilter { function filter(n: int): bool { throw new Error("no") } } }
    SortFilterProxyModel { id: n; model: src; sorters: FunctionSorter { function compare(l: D, r: QtObject): int { return 0 } } }
    SortFilterProxyModel { id: o; model: src; sorters: FunctionSorter { function compare(l: int, r: int): int { return l - r } } }
    SortFilterProxyModel { id: p; model: src; sorters: FunctionSorter { function compare(l: Z, r: Z): int { return l.name < r.name ? -1 : l.name > r.name ? 1 : 0 } } }
    SortFilterProxyModel { id: q; model: src; sorters: FunctionSorter { function compare(l: D, r: D): real { return (l.n - r.n) / 100 } } }
    Component.onCompleted: {
        for (var x of [["a",a],["b",b],["c",c],["d",d],["e",e],["f",f],["g",g],["h",h],["i",i],["j",j],["k",k],["l",l],["m",m],["n",n],["o",o],["p",p],["q",q]])
            console.log(x[0], x[1].rowCount(), names(x[1]))
        gs.sortOrder = Qt.DescendingOrder; console.log(names(g))
        root.least = 5; console.log(names(a)); a.invalidate(); console.log(names(a))
        src.append({ n: 4, ok: true, name: "four" }); console.log(names(a))
        root.least = 0; ff.invalidate(); console.log(names(a))
        src.setProperty(0, "n", -1); console.log(names(a))
        Qt.quit()
    }
}
