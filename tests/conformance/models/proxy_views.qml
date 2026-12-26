// The delegates of views on a proxy: kept when the order changes, made again when the source moves rows.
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
    SortFilterProxyModel { id: p; model: src; sorters: RoleSorter { id: rs; roleName: "n" } filters: ValueFilter { id: vf; enabled: false; roleName: "n"; value: 3; inverted: true } }
    component T: Item { required property string name; required property int index; property string made; height: 10; width: 10
        Component.onCompleted: { made = name; console.log("+", name) } Component.onDestruction: console.log("-", made)
        onIndexChanged: console.log("i", name, index); onNameChanged: console.log("n", made, name) }
    function show(v) { var r = []; for (var i = 0; i < v.count; ++i) { var t = v.itemAtIndex ? v.itemAtIndex(i) : v.itemAt(i); r.push(t ? t.index + ":" + t.name + "(" + t.made + ")" + t.y : null) } return r.join(" ") }
    ListView { id: lv; width: 100; height: 400; model: p; delegate: T {} }
    Column { Repeater { id: rp; model: p; delegate: T {} } }
    property var steps: [
        () => { rs.sortOrder = Qt.DescendingOrder },
        () => { src.setProperty(0, "n", 11) },
        () => { vf.value = 10; vf.enabled = true },
        () => { src.move(0, 2, 1) },
        () => { p.sorters = [] },
        () => { src.move(0, 2, 1) },
    ]
    property int at: 0
    Timer { interval: 60; running: true; repeat: true
        onTriggered: {
            console.log("L", show(lv)); console.log("R", show(rp))
            if (root.at == root.steps.length) return Qt.quit()
            console.log("=== step", root.at); root.steps[root.at++]()
        }
    }
}
