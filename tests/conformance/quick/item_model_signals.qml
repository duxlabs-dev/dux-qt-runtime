import QtQuick
Item {
    id: root
    ListModel { id: lm; ListElement { n: 1; t: "a" } ListElement { n: 2; t: "b" } }
    function a(x) { let o = []; for (let i = 0; i < x.length; i++) o.push(typeof x[i] == "object" && x[i] && x[i].length !== undefined ? "[" + x[i] + "]" : x[i]); return o.join(" ") }
    function l(name, x) { console.log(name, a(x), "count", lm.count, lm.rowCount()) }
    Connections {
        target: lm
        function onCountChanged() { console.log("countChanged", lm.count) }
        function onDataChanged(tl, br, r) { root.l("dataChanged", arguments) }
        function onRowsInserted(p, a, b) { root.l("rowsInserted", arguments) }
        function onRowsAboutToBeInserted(p, a, b) { root.l("rowsAboutToBeInserted", arguments) }
        function onRowsRemoved(p, a, b) { root.l("rowsRemoved", arguments) }
        function onRowsAboutToBeRemoved(p, a, b) { root.l("rowsAboutToBeRemoved", arguments) }
        function onRowsMoved(p, a, b, c, d) { root.l("rowsMoved", arguments) }
        function onRowsAboutToBeMoved(p, a, b, c, d) { root.l("rowsAboutToBeMoved", arguments) }
        function onColumnsInserted(p, a, b) { root.l("columnsInserted", arguments) }
        function onColumnsRemoved(p, a, b) { root.l("columnsRemoved", arguments) }
        function onColumnsMoved(p, a, b, c, d) { root.l("columnsMoved", arguments) }
        function onColumnsAboutToBeInserted(p, a, b) { root.l("columnsAboutToBeInserted", arguments) }
        function onColumnsAboutToBeRemoved(p, a, b) { root.l("columnsAboutToBeRemoved", arguments) }
        function onColumnsAboutToBeMoved(p, a, b, c, d) { root.l("columnsAboutToBeMoved", arguments) }
        function onHeaderDataChanged(o, a, b) { root.l("headerDataChanged", arguments) }
        function onLayoutChanged() { root.l("layoutChanged", arguments) }
        function onLayoutAboutToBeChanged() { root.l("layoutAboutToBeChanged", arguments) }
        function onModelReset() { root.l("modelReset", arguments) }
        function onModelAboutToBeReset() { root.l("modelAboutToBeReset", arguments) }
    }
    ListModel { id: dyn; dynamicRoles: true }
    Connections { target: dyn
        function onRowsAboutToBeInserted(p, a, b) { console.log("d about", a, b, dyn.count) }
        function onRowsInserted(p, a, b) { console.log("d ins", a, b, dyn.count) }
        function onDataChanged(p, a, b) { console.log("d data", p, a, b) }
        function onCountChanged() { console.log("d count", dyn.count) }
        function onRowsAboutToBeRemoved(p, a, b) { console.log("d about rem", a, b, dyn.count) }
        function onRowsRemoved(p, a, b) { console.log("d rem", a, b, dyn.count) }
    }
    Repeater { model: lm; Item { required property int n; Component.onCompleted: console.log("item", n); Component.onDestruction: console.log("gone", n); onNChanged: console.log("n", n) } }
    Component.onCompleted: {
        let steps = {
            append: () => lm.append({n: 3, t: "c"}), appendArray: () => lm.append([{n: 4, t: "d"}, {n: 5, t: "e"}]), insert: () => lm.insert(1, {n: 6}),
            appendEmpty: () => lm.append([]), set: () => lm.set(0, {n: 10, t: "z"}), setSame: () => lm.set(0, {n: 10, t: "z"}), setProperty: () => lm.setProperty(1, "t", "q"), setAtEnd: () => lm.set(lm.count, {n: 11}),
            move: () => lm.move(0, 2, 1), moveBack: () => lm.move(3, 1, 2), moveSame: () => lm.move(1, 1, 1), move2: () => lm.move(0, 3, 2), remove: () => lm.remove(1), remove2: () => lm.remove(0, 2), removeNone: () => lm.remove(0, 0),
            write: () => lm.get(0).n = 77, clear: () => lm.clear(), clearEmpty: () => lm.clear(), again: () => lm.append({n: 1}), setData: () => lm.setData(lm.index(0, 0), 5, 0), newRole: () => lm.setProperty(0, "zz", 1), dyn: () => { dyn.append({a: 1}); dyn.append({b: "x"}); dyn.set(0, {a: 2, c: 3}); dyn.insert(0, [{a: 1}, {a: 2}]); dyn.remove(0, 2); dyn.clear() }
        }
        for (let k in steps) { console.log("--", k); steps[k]() }
        Qt.quit()
    }
}
