// What a SortFilterProxyModel tells when its source, its filters or its sorters change, and with a fixed order.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src
        ListElement { n: 3; name: "pear" }
        ListElement { n: 10; name: "Apple" }
        ListElement { n: 2; name: "fig" }
        ListElement { n: 7; name: "banana" }
    }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0)); return r.join() }
    SortFilterProxyModel { id: p; model: src
        filters: ValueFilter { id: vf; roleName: "n"; value: 2; inverted: true }
        onRowsAboutToBeInserted: (q, f, l) => console.log("ins?", f, l, names(p))
        onRowsInserted: (q, f, l) => console.log("ins", f, l)
        onRowsAboutToBeRemoved: (q, f, l) => console.log("rem?", f, l, names(p))
        onRowsRemoved: (q, f, l) => console.log("rem", f, l)
        onRowsMoved: (q, f, l, t, d) => console.log("mov", f, l, d)
        onDataChanged: (f, l, r) => console.log("dat", f.row, l.row, r)
        onLayoutChanged: (x, h) => console.log("lay", x, h)
        onModelReset: console.log("reset")
        onModelChanged: console.log("modelChanged")
        onSourceModelChanged: console.log("sourceModelChanged")
    }
    Connections { target: src
        function onRowsAboutToBeRemoved(q, f, l) { console.log("src rem?", f, l) }
        function onRowsRemoved(q, f, l) { console.log("src rem", f, l) }
        function onRowsInserted(q, f, l) { console.log("src ins", f, l) }
        function onDataChanged(f, l, r) { console.log("src dat", f.row, r) }
    }
    SortFilterProxyModel { id: z; model: src; sorters: RoleSorter { id: rs; roleName: "n" }
        onRowsInserted: (q, f, l) => console.log("z ins", f, l)
        onRowsRemoved: (q, f, l) => console.log("z rem", f, l)
        onLayoutChanged: (x, h) => console.log("z lay", x, h)
        onDataChanged: (f, l, r) => console.log("z dat", f.row, l.row, r) }
    Component.onCompleted: {
        console.log("-- value"); vf.value = 3; console.log(names(p))
        console.log("-- same"); vf.value = 3
        console.log("-- unused"); vf.value = 99
        console.log("-- invalidate"); p.invalidate()
        console.log("-- invalidateSorter"); p.invalidateSorter()
        console.log("-- set in order"); src.setProperty(0, "n", 4); console.log(names(z))
        console.log("-- set out of order"); src.setProperty(0, "n", 1); console.log(names(z))
        console.log("-- set same"); src.setProperty(0, "n", 1);
        console.log("-- set two"); src.set(1, { n: 0, name: "both" }); console.log(names(z))
        console.log("-- remove 2"); src.remove(1, 2); console.log(names(z))
        console.log("-- insert"); src.insert(1, [{ n: 5, name: "five" }, { n: 0, name: "zero" }, { n: 6, name: "six" }, { n: 50, name: "fifty" }]); console.log(names(z), names(p))
        z.dynamicSortFilter = false
        console.log("-- static insert"); src.insert(1, [{ n: 1, name: "s1" }, { n: 2, name: "s2" }]); console.log(names(z))
        console.log("-- static insert 0"); src.insert(0, [{ n: 100, name: "s3" }]); console.log(names(z))
        console.log("-- static remove"); src.remove(2, 3); console.log(names(z))
        console.log("-- off"); rs.enabled = false; console.log(names(z))
        p.dynamicSortFilter = false
        console.log("-- static filter value"); vf.value = 5; console.log(names(p))
        console.log("-- static filter set"); src.setProperty(1, "n", 5); console.log(names(p))
        console.log("-- static filter append"); src.append({ n: 5, name: "e5" }); console.log(names(p))
        console.log("-- static move"); src.move(0, 1, 1); console.log(names(p), names(z))
        console.log("-- clear"); src.clear()
        console.log("-- writes"); src.append({ n: 5, name: "e5" }); src.append({ n: 4, name: "e4" }); console.log(p.setData(p.index(0, 0), "w", 0), names(p), names(src))
        Qt.quit()
    }
}
