// How filters compare values of different types, and limits that are outside their range.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src; dynamicRoles: true }
    function idx(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.mapToSource(p.index(i, 0)).row); return r.join() }
    SortFilterProxyModel { id: v; model: src; filters: ValueFilter { id: vf; roleName: "x" } }
    SortFilterProxyModel { id: r; model: src; filters: RangeFilter { id: rf; roleName: "x" } }
    SortFilterProxyModel { id: t; model: src; sorters: StringSorter { id: st; roleName: "x" } }
    SortFilterProxyModel { id: x; model: src; filters: RegExpFilter { id: xf; roleName: "x" } }
    Component.onCompleted: {
        var all = [3, "3", 3.5, true, "true", false, "", "abc", "ABC", 0, "Zed", new Date(2020, 1, 1), new Date(2021, 1, 1), "2020-02-01", null, undefined, "é", -1, "10", 10, "e", "f"]
        for (var a of all) src.append({ x: a })
        console.log("string", idx(t))
        for (var a of all) { vf.value = a; console.log("value", a, idx(v)) }
        vf.value = "#ff0000"; console.log(idx(v))
        console.log("range", idx(r), rf.minimum, rf.maximum)
        for (var [a, b] of [[3, 10], [0, undefined], ["a", "z"], [undefined, 3], [3, 3], [10, 3], [new Date(2020, 5, 1), undefined], ["3", "5"], [false, true]]) {
            rf.minimum = a; rf.maximum = b; console.log("range", a, b, idx(r)) }
        rf.minimum = rf.exclusive(3); rf.maximum = 10; console.log("ex", rf.minimum, idx(r))
        rf.minimum = 3; rf.maximum = rf.exclusive(10); console.log("ex", rf.maximum, idx(r)); rf.minimum = rf.exclusive(undefined); console.log(rf.minimum, idx(r))
        console.log("re", xf.regExp, idx(x))
        for (var e of [/3/, /^a/, /^a/i, /true/, /^$/, /./, /2020/, /b\w/g]) { xf.regExp = e; console.log("re", xf.regExp, idx(x)) }
        Qt.quit()
    }
}
