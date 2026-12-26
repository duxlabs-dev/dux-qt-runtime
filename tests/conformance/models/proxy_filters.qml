// What each filter of a SortFilterProxyModel lets through, inverted, combined and with roles that are missing.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src; ListElement { n: 3; name: "c" } ListElement { n: 1; name: "a" } ListElement { n: 2; name: "b" } ListElement { n: 3; name: "" } }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0) + p.data(p.index(i, 0), 1)); return r.join() }
    ValueFilter { id: v1; roleName: "n" }
    ValueFilter { id: v2; roleName: "n"; value: undefined }
    ValueFilter { id: v3; roleName: "n"; value: null }
    ValueFilter { id: v4 }
    ValueFilter { id: v5; roleName: "zip"; value: 3 }
    ValueFilter { id: v6; roleName: "zip"; value: 3; inverted: true }
    RangeFilter { id: r1 } RangeFilter { id: r2; roleName: "zip"; minimum: 1 } RangeFilter { id: r3; roleName: "n"; minimum: exclusive(2) } RangeFilter { id: r4; roleName: "n"; maximum: exclusive(3); minimum: 2 }
    RegExpFilter { id: x1 } RegExpFilter { id: x2; roleName: "name" } RegExpFilter { id: x3; roleName: "name"; regExp: /a/; inverted: true }
    RoleSorter { id: s1 } RoleSorter { id: s2; roleName: "zip" } StringSorter { id: s3; roleName: "n" } 
    FunctionSorter { id: s5 } FunctionFilter { id: f1 } AllOfFilter { id: a1 } AnyOfFilter { id: a2 } AnyOfFilter { id: a3; ValueFilter { enabled: false; roleName: "n"; value: 1 } }
    AllOfFilter { id: a4; ValueFilter { roleName: "n"; value: 3 } ValueFilter { roleName: "name"; value: "c" } } AllOfFilter { id: a5; ValueFilter { enabled: false; roleName: "n"; value: 1 } }
    AnyOfFilter { id: a6; AnyOfFilter {} ValueFilter { roleName: "n"; value: 1 } }
    AnyOfFilter { id: a7; inverted: true; ValueFilter { enabled: false; roleName: "n"; value: 1 } }
    AnyOfFilter { id: a8; ValueFilter { roleName: "zip"; value: 1 } }
    SortFilterProxyModel { id: p; model: src }
    Component.onCompleted: {
        for (var f of [v1, v2, v3, v4, v5, v6, r1, r2, r3, r4, x1, x2, x3, f1, a1, a2, a3, a4, a5, a6, a7, a8]) { p.filters = [f]; console.log(f, f.roleName, f.column, f.inverted, "=>", names(p)) }
        p.filters = []
        for (var s of [s1, s2, s3, s5]) { p.sorters = [s]; console.log(s, s.roleName, s.column, "=>", names(p)) }
        console.log(v1.value, v2.value, v3.value, r1.minimum, x1.regExp, s3.locale.name)
        p.filters = [v1]; v1.value = 3; console.log(names(p)); v1.value = undefined; console.log(names(p)); v1.value = null; console.log(names(p))
        try { v1.roleName = undefined } catch (e) { console.log(e) }
        console.log(v1.roleName, p.filters.push, p.sorters.length)
        p.filters.push(v6); console.log(p.filters.length);
        v1.invalidateModel.connect(() => console.log("im")); v1.invalidateCache.connect(f => console.log("ic", f)); v1.enabledChanged.connect(() => console.log("ec")); v1.roleNameChanged.connect(() => console.log("rc")); v1.valueChanged.connect(() => console.log("vc"))
        v1.enabled = false; v1.value = 5; v1.roleName = "name"; v1.enabled = true; v1.value = 6; v1.column = 0; v1.invalidate(); v1.invalidate(true); v1.value = "6"
        s1.invalidateModel.connect(() => console.log("im")); s1.invalidateCache.connect(f => console.log("ic", f)); s1.priorityChanged.connect(() => console.log("pc")); s1.sortOrderChanged.connect(() => console.log("oc"))
        s1.priority = 3; s1.sortOrder = 1; s1.enabled = false; s1.priority = 1; s1.sortOrder = 0; s1.enabled = true
        Qt.quit()
    }
}
