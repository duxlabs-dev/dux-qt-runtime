// A TableModel behind a proxy.
import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    id: root
    TableModel { id: tm
        TableModelColumn { display: "a"; edit: "e" } TableModelColumn { display: "b" }
        rows: [{ a: 3, b: "x", e: 1 }, { a: 1, b: "3", e: 2 }, { a: 2, b: "y", e: 3 }, { a: 3, b: "a", e: 4 }, { a: 5, b: "3", e: 5 }] }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0) + "/" + p.data(p.index(i, 1), 0)); return r.join() }
    SortFilterProxyModel { id: p; model: tm; filters: ValueFilter { id: vf; roleName: "display"; value: 3 } }
    SortFilterProxyModel { id: q; model: tm; sorters: RoleSorter { id: s; roleName: "display" } }
    SortFilterProxyModel { id: c; model: tm; filters: [ ValueFilter { roleName: "display"; column: 1; value: 3 }, RangeFilter { roleName: "edit"; column: 0; maximum: 3 } ] }
    SortFilterProxyModel { id: f; model: tm; filters: FunctionFilter { id: ff; function filter(display: var): bool { console.log("f", display); return display == 3 } } }
    SortFilterProxyModel { id: any; model: tm; filters: AnyOfFilter { id: af; ValueFilter { roleName: "display"; column: 1; value: 3 } ValueFilter { id: v2; roleName: "display"; column: 0; value: 3 } } }
    SortFilterProxyModel { id: own; model: TableModel { TableModelColumn { display: "n" } rows: [{ n: 4 }, { n: 3 }] } filters: RangeFilter { roleName: "display"; minimum: 4 } }
    Component.onCompleted: {
        console.log("own", own.rowCount(), own.data(own.index(0, 0), 0))
        console.log("columns", p.columnCount(), names(p))
        for (var i of [0, 1, 2, -1, -5]) { vf.column = i; console.log("filter", i, names(p)) }
        for (var i of [0, 1, 2, -1]) { s.column = i; console.log("sort", i, names(q)) }
        console.log("both", names(c)); console.log("f", names(f)); ff.column = 1; console.log("f", names(f))
        console.log("any", names(any)); console.log(af.column); af.column = 1; console.log(af.column, names(any)); af.inverted = true; console.log(names(any))
        v2.enabled = false; console.log(names(any)); v2.inverted = true; v2.enabled = true; console.log(names(any)); af.enabled = false; console.log(names(any))
        console.log(af.filters.length, af.filters); af.filters = []; af.enabled = true; console.log("empty any", names(any)); af.inverted = false; console.log(names(any))
        console.log(p.headerData(0, Qt.Horizontal), p.headerData(1, Qt.Vertical))
        Qt.quit()
    }
}
