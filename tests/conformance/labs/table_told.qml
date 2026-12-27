// A TableModel tells its own signals first and its views after that, also when all rows are replaced.
import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    id: root
    component Told: Connections {
        required property string name
        function onModelAboutToBeReset() { console.log(name, "about to reset", target.rows.length) }
        function onModelReset() { console.log(name, "reset", target.rows.length) }
        function onRowsAboutToBeInserted(parent, first, last) { console.log(name, "about to insert", first, last, target.rows.length) }
        function onRowsInserted(parent, first, last) { console.log(name, "inserted", first, last, target.rows.length) }
        function onRowsAboutToBeRemoved(parent, first, last) { console.log(name, "about to remove", first, last, target.rows.length) }
        function onRowsRemoved(parent, first, last) { console.log(name, "removed", first, last, target.rows.length) }
        function onRowsMoved(parent, start, end, destination, row) { console.log(name, "moved", start, end, row) }
        function onRowsChanged() { console.log(name, "rows changed") }
    }
    TableModel {
        id: table
        TableModelColumn { display: "name" }
        rows: [{ name: "a" }, { name: "b" }]
    }
    TreeModel {
        id: tree
        TableModelColumn { display: "name" }
        rows: [{ name: "a", rows: [{ name: "b" }] }]
    }
    Repeater {
        id: repeater
        delegate: Item {
            required property string display
            Component.onCompleted: console.log("made", display)
            Component.onDestruction: console.log("gone", display)
        }
    }
    function step(name, change) {
        console.log("--", name);
        change();
    }
    Component.onCompleted: {
        repeater.model = table;
        toldTable.target = table;
        toldTree.target = tree;
        step("append", () => table.appendRow({ name: "c" }));
        step("insert", () => table.insertRow(0, { name: "d" }));
        step("move", () => table.moveRow(0, 2));
        step("remove", () => table.removeRow(0));
        step("replace", () => table.rows = [{ name: "x" }]);
        step("clear", () => table.clear());
        step("tree", () => tree.rows = [{ name: "c" }]);
        Qt.quit();
    }
    Told { id: toldTable; name: "table"; target: null }
    Told { id: toldTree; name: "tree"; target: null }
}
