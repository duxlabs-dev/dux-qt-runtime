// What a TreeModel says of indexes below a row: of the row itself, never of the root row with the same number.
import QtQuick
import Qt.labs.qmlmodels
Item {
    TreeModel {
        id: tree
        TableModelColumn { display: "name" }
        TableModelColumn { display: "size" }
        rows: [
            { name: "a", size: 1, rows: [{ name: "a1", size: 2 }, { name: "a2", size: 3, rows: [{ name: "leaf", size: 4 }] }] },
            { name: "b", size: 5 }
        ]
    }
    TableModel {
        id: table
        TableModelColumn { display: "name" }
        rows: [{ name: "a" }]
    }
    function show(name, index) {
        const above = [];
        for (let i = index; i.valid; i = i.parent)
            above.push(i.row + "," + i.column);
        console.log(name, above.join(" in ") || "invalid", index.valid ? tree.data(index, Qt.DisplayRole) : "");
    }
    Component.onCompleted: {
        const paths = { a: [0], b: [1], a1: [0, 0], a2: [0, 1], leaf: [0, 1, 0] };
        for (const name in paths) {
            const index = tree.index(paths[name], 1);
            show(name, index);
            show(" parent", tree.parent(index));
            show(" sibling", tree.sibling(0, 0, index));
            show(" next", tree.sibling(1, 0, index));
            show(" none", tree.sibling(2, 0, index));
            console.log(" below", tree.hasChildren(tree.index(paths[name], 0)), tree.hasChildren(index), tree.rowCount(index), tree.flags(index));
        }
        console.log(tree.hasChildren(), table.hasChildren(), table.hasChildren(table.index(0, 0)));
        show("in a table", table.parent(table.index(0, 0)));
        console.log(table.flags(table.index(0, 0)));
        const found = (from, text) => tree.match(tree.index(from, 0), Qt.DisplayRole, text, 5).map(i => tree.data(i, Qt.DisplayRole));
        console.log(found([0], "a"), found([0, 0], "a"), found([0, 1], "a"), found([0, 0], "b"));
        Qt.quit();
    }
}
