// Several sorters: priorities, the primary one, options of StringSorter, and roles that are missing.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src
        ListElement { g: 2; n: 1; name: "b2" }
        ListElement { g: 1; n: 2; name: "a10" }
        ListElement { g: 2; n: 3; name: "a-2" }
        ListElement { g: 1; n: 4; name: "B1" }
        ListElement { g: 1; n: 5; name: "A2" }
        ListElement { g: 2; n: 6; name: "é" }
    }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 0)); return r.join() }
    SortFilterProxyModel { id: p; model: src
        sorters: [ RoleSorter { id: g; roleName: "g" }, StringSorter { id: s; roleName: "name" } ] }
    SortFilterProxyModel { id: q; model: src
        sorters: [ RoleSorter { id: g2; roleName: "g"; priority: 1 }, RoleSorter { id: n2; roleName: "n"; sortOrder: Qt.DescendingOrder; priority: 0 } ]
        onPrimarySorterChanged: console.log("primary changed") }
    SortFilterProxyModel { id: bad; model: src; filters: ValueFilter { value: 3 } sorters: RoleSorter {} }
    SortFilterProxyModel { id: bad2; model: src; filters: ValueFilter { roleName: "nope"; value: 3 } sorters: RoleSorter { roleName: "nope" } }
    SortFilterProxyModel { id: bad3; model: src; filters: ValueFilter { roleName: "n" } }
    SortFilterProxyModel { id: bad4; model: src; filters: ValueFilter { roleName: "n"; value: "3" } }
    SortFilterProxyModel { id: rg; model: src; filters: RangeFilter { id: rf; roleName: "n"; minimum: 3 } }
    ListView { id: lv;  width: 100; height: 400; model: p; delegate: Text { required property string name; required property int index; text: index + name } }
    Repeater { id: rp; model: rg; delegate: Item { required property string name; required property int n; required property int index } }
    Component.onCompleted: {
        console.log("two", names(p))
        s.numericMode = true; console.log("numeric", names(p))
        s.ignorePunctuation = true; console.log("punct", names(p))
        s.caseSensitivity = Qt.CaseInsensitive; console.log("insens", names(p))
        s.caseSensitivity = Qt.CaseSensitive; console.log("sens", names(p))
        s.sortOrder = Qt.DescendingOrder; console.log("desc", names(p))
        s.priority = -1; console.log("prio", names(p), g.priority, s.priority)
        console.log("q", names(q))
        q.setPrimarySorter(g2); console.log("primary", names(q), g2.priority, n2.priority)
        q.setPrimarySorter(null); console.log("null", names(q))
        q.setPrimarySorter(s); console.log("other", names(q))
        console.log("bad", names(bad), "|", names(bad2), "|", names(bad3), "|", names(bad4))
        console.log("rg", names(rg)); rf.exclusive(3); console.log("ex 3", names(rg))
        rf.maximum = 5; console.log("max", names(rg)); rf.exclusive(5); console.log("ex 5", names(rg))
        rf.minimum = undefined; console.log("no min", names(rg), rf.minimum)
        rf.minimum = 3; console.log("min 3", names(rg))
        rf.minimum = 9; console.log("over", names(rg))
        rf.minimum = "a"; console.log("text", names(rg))
        for (var i = 0; i < rp.count; ++i) console.log(rp.itemAt(i).index, rp.itemAt(i).name)
        console.log(lv.count, lv.itemAtIndex(0) ? lv.itemAtIndex(0).text : null)
        Qt.quit()
    }
}
