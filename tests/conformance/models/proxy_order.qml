// The order that stays when sorters go, and `sort`.
import QtQuick
import QtQml.Models
Item {
    id: root
    ListModel { id: src; ListElement { n: 3; name: "c" } ListElement { n: 1; name: "a" } ListElement { n: 2; name: "b" } }
    function names(p) { var r = []; for (var i = 0; i < p.rowCount(); ++i) r.push(p.data(p.index(i, 0), 1)); return r.join() }
    SortFilterProxyModel { id: bare; model: src }
    SortFilterProxyModel { id: p; model: src; sorters: RoleSorter { id: s; roleName: "n" } }
    RoleSorter { id: t; roleName: "name"; sortOrder: Qt.DescendingOrder }
    Component.onCompleted: {
        console.log(names(bare)); bare.sort(0, 1); console.log("bare desc", names(bare)); bare.sort(0, 0); console.log("bare asc", names(bare))
        bare.sort(0, 1); bare.sorters = [t]; console.log(names(bare)); bare.sorters = []; console.log("gone", names(bare)); bare.invalidate(); console.log(names(bare)); src.append({ n: 4, name: "d" }); console.log("app", names(bare))
        console.log(names(p)); p.sorters = []; console.log("asc gone", names(p)); p.sorters = [s, t]; s.sortOrder = 1; console.log(names(p)); s.enabled = false; console.log("off", names(p)); t.enabled = false; console.log("both off", names(p)); p.sorters = []; console.log("gone", names(p)); src.append({ n: 5, name: "e" }); console.log("app", names(p)); p.invalidate(); console.log(names(p))
        Qt.quit()
    }
}
