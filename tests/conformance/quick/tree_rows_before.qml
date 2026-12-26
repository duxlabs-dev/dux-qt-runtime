import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    TreeModel {
        id: nodes
        TableModelColumn { display: "name" }
        onRowsInserted: (parent, first, last) => console.log("rows inserted", parent.valid, first, last)
        onRowsRemoved: (parent, first, last) => console.log("rows removed", parent.valid, first, last)
        rows: [
            { name: "A" },
            { name: "B", rows: [{ name: "B1", rows: [{ name: "leaf" }] }, { name: "B2" }] },
            { name: "C", rows: [{ name: "C1" }] },
            { name: "D", rows: [{ name: "D1" }] }
        ]
    }
    TreeView {
        id: tree
        width: 240; height: 400
        model: nodes
        selectionModel: ItemSelectionModel { id: chosen }
        delegate: Item {
            required property string display
            required property bool expanded
            required property bool selected
            required property bool current
            implicitWidth: 80; implicitHeight: 20
        }
        onCurrentRowChanged: console.log("current row", currentRow)
        onExpanded: (row, depth) => console.log("expanded", row, depth)
        onCollapsed: (row, recursively) => console.log("collapsed", row, recursively)
    }
    function show(what) {
        tree.forceLayout()
        const cells = []
        for (let row = 0; row < tree.rows; ++row) {
            const cell = tree.itemAtCell(Qt.point(0, row))
            cells.push("-".repeat(tree.depth(row)) + cell.display + (tree.isExpanded(row) ? "v" : "") + (cell.expanded ? "v" : "") + (cell.selected ? "+" : "") + (cell.current ? "*" : ""))
        }
        console.log(what, "|", cells.join(" "), "|", tree.currentRow, chosen.selectedIndexes.length)
    }
    Component.onCompleted: {
        tree.expand(1)
        tree.expand(2)
        const M = ItemSelectionModel
        chosen.setCurrentIndex(nodes.index([1, 0, 0], 0), M.Select)
        chosen.select(nodes.index([1, 1], 0), M.Select)
        chosen.select(nodes.index([3], 0), M.Select)
        show("B and B1 open")
        nodes.removeRow(nodes.index([0], 0))
        show("without A")
        nodes.insertRow(0, { name: "first" })
        show("one before")
        nodes.insertRow(2, { name: "second" })
        show("one after")
        nodes.removeRow(nodes.index([1], 0))
        show("without B")
        nodes.insertRow(1, { name: "B again", rows: [{ name: "new" }] })
        show("another B")
        Qt.quit()
    }
}
