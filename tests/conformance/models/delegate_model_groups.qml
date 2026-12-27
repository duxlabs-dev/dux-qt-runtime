import QtQuick
import QtQml.Models
Item {
    id: root
    function part(l) { let a = []; for (let i = 0; i < l.length; ++i) a.push([l[i].index, l[i].count, l[i].moveId].join(":")); return a.join(" ") }
    ListModel { id: rows; ListElement { name: "c"; n: 3 } ListElement { name: "a"; n: 1 } ListElement { name: "b"; n: 2 } }
    DelegateModel {
        id: dm
        model: rows
        delegate: Item { objectName: name; property int vi: DelegateModel.itemsIndex; property bool sel: DelegateModel.inSelected
            Component.onCompleted: console.log("made", name, index, vi, DelegateModel.inItems, DelegateModel.inPersistedItems, JSON.stringify(DelegateModel.groups), DelegateModel.isUnresolved, DelegateModel.model === model)
            onViChanged: console.log("vi", name, vi, index); onSelChanged: console.log("sel", name, sel) }
        groups: [ DelegateModelGroup { id: sg; name: "selected"; includeByDefault: false; onCountChanged: console.log("sel count", count) ; onChanged: (r, i) => console.log("sel changed", part(r), part(i)) } ]
        items.onChanged: (r, i) => console.log("items changed", part(r), part(i))
        onCountChanged: console.log("dm count", count)
    }
    Repeater { id: rep; model: dm
        onItemAdded: (i, it) => console.log("added", i, it.objectName)
        onItemRemoved: (i, it) => console.log("removed", i, it ? it.objectName : it)
        onCountChanged: console.log("rcount", count) }
    function show(m) { let a = []; for (let i = 0; i < rep.count; ++i) a.push(rep.itemAt(i) && rep.itemAt(i).objectName); console.log(m, rep.count, a, dm.count, dm.items.count, sg.count) }
    Component.onCompleted: {
        show("start")
        console.log(dm.items.name, dm.items.includeByDefault, dm.persistedItems.name, dm.persistedItems.includeByDefault, dm.persistedItems.count, dm.filterOnGroup, dm.groups.length)
        dm.items.move(0, 2); show("move")
        dm.items.addGroups(0, 2, "selected"); show("add")
        let g = dm.items.get(0)
        console.log(g.model.name, g.model.index, g.itemsIndex, g.inItems, g.inSelected, g.selectedIndex, JSON.stringify(g.groups), g.isUnresolved)
        dm.filterOnGroup = "selected"; show("filter")
        g.inSelected = false; show("off")
        rows.append({name: "d", n: 4}); show("append")
        dm.filterOnGroup = "items"; show("back")
        rows.remove(0); show("removed c")
        dm.items.setGroups(0, 1, ["selected"]); show("setGroups")
        dm.items.remove(0); show("items.remove")
        rows.setProperty(0, "name", "zz"); show("set")
        console.log(dm.items.get(9), sg.get(0).model.name)
        Qt.quit()
    }
}
