// The signals of a SortFilterProxyModel, for each change of its source, filter and sorter.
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
        sorters: RoleSorter { id: rs; roleName: "n" }
        onRowsInserted: (q, f, l) => console.log("ins", f, l)
        onRowsRemoved: (q, f, l) => console.log("rem", f, l)
        onRowsMoved: (q, f, l, t, d) => console.log("mov", f, l, d)
        onDataChanged: (f, l, r) => console.log("dat", f.row, l.row, r)
        onLayoutChanged: (x, h) => console.log("lay", x, h)
        onLayoutAboutToBeChanged: (x, h) => console.log("layabout", x, h)
        onModelReset: console.log("reset")
        onModelChanged: console.log("modelChanged")
        onSourceModelChanged: console.log("sourceModelChanged")
        onFiltersChanged: console.log("filtersChanged")
        onSortersChanged: console.log("sortersChanged")
        onDynamicSortFilterChanged: console.log("dynChanged")
        onPrimarySorterChanged: console.log("primary")
    }
    Component.onCompleted: {
        console.log("0", names(p))
        src.append({ name: "kiwi", n: 5 }); console.log("append", names(p))
        src.append({ name: "two", n: 2 }); console.log("append 2", names(p))
        src.setProperty(0, "n", 20); console.log("set n", names(p))
        src.setProperty(0, "name", "PEAR"); console.log("set name", names(p))
        src.setProperty(0, "n", 2); console.log("set filtered", names(p))
        src.setProperty(0, "n", 4); console.log("set unfiltered", names(p))
        src.move(0, 2, 1); console.log("move", names(p))
        src.remove(1); console.log("remove", names(p))
        src.insert(0, [{ name: "x", n: 6 }, { name: "y", n: 100 }]); console.log("insert 2", names(p))
        vf.value = 6; console.log("value", names(p))
        vf.inverted = false; console.log("inverted", names(p))
        vf.enabled = false; console.log("enabled", names(p))
        rs.sortOrder = Qt.DescendingOrder; console.log("order", names(p))
        rs.roleName = "name"; console.log("role", names(p))
        rs.enabled = false; console.log("sorter off", names(p))
        p.dynamicSortFilter = false
        rs.enabled = true; console.log("sorter on", names(p))
        src.append({ name: "aaa", n: 6 }); console.log("static append", names(p))
        src.setProperty(0, "name", "zzz"); console.log("static set", names(p))
        p.invalidate(); console.log("invalidate", names(p))
        p.dynamicSortFilter = true; console.log("dyn", names(p))
        Qt.quit()
    }
}
