// Filters and sorters of one column, or of any.
import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    id: root
    TableModel { id: tm
        TableModelColumn { display: "a" } TableModelColumn { display: "b" }
        rows: [{ a: 3, b: "x" }, { a: 1, b: "3" }, { a: 2, b: "y" }, { a: 3, b: "3" }, { a: "x", b: 3 }] }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0) + "/" + p.data(p.index(i, 1), 0)); return r.join() }
    SortFilterProxyModel { id: p; model: tm }
    ValueFilter { id: v; roleName: "display"; value: 3; inverted: true }
    AllOfFilter { id: all; ValueFilter { roleName: "display"; value: 3 } ValueFilter { roleName: "display"; value: "x" } }
    AllOfFilter { id: all2; ValueFilter { roleName: "display"; value: 3 } ValueFilter { roleName: "display"; value: "x"; column: 1 } }
    AnyOfFilter { id: any; ValueFilter { roleName: "display"; value: 3; inverted: true } ValueFilter { roleName: "display"; value: "x"; column: 1 } }
    AllOfFilter { id: inv; inverted: true; ValueFilter { roleName: "display"; value: 3 } }
    ValueFilter { id: w; roleName: "display"; value: 3 }
    ValueFilter { id: x; roleName: "display"; value: "x" }
    AnyOfFilter { id: nest; AnyOfFilter { ValueFilter { enabled: false; roleName: "display"; value: 1 } } ValueFilter { roleName: "display"; value: 1 } }
    AllOfFilter { id: nest2; inverted: true; AllOfFilter {} }
    AnyOfFilter { id: nest3; AnyOfFilter { inverted: true } ValueFilter { roleName: "display"; value: 1 } }
    FunctionFilter { id: ff; inverted: true; function filter(display: string): bool { return display == "3" } }
    FunctionFilter { id: none; inverted: true }
    Component.onCompleted: {
        for (var [n, f] of [["v", [v]], ["all", [all]], ["all2", [all2]], ["any", [any]], ["inv", [inv]], ["w x", [w, x]], ["nest", [nest]], ["nest2", [nest2]], ["nest3", [nest3]], ["ff", [ff]], ["none", [none]]]) { p.filters = f; console.log(n, names(p)) }
        Qt.quit()
    }
}
