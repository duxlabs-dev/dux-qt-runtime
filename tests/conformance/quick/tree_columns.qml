import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    TreeModel {
        id: nodes
        TableModelColumn { display: "name" }
        TableModelColumn { display: "size" }
        rows: [{ name: "A", size: "1", rows: [{ name: "A1", size: "2" }] }, { name: "B", size: "3" }]
    }
    TreeView {
        id: tree
        width: 240; height: 240
        model: nodes
        selectionModel: ItemSelectionModel { id: chosen }
        delegate: Item {
            required property string display
            required property bool selected
            required property bool current
            implicitWidth: 80; implicitHeight: 20
        }
    }
    function show(what) {
        tree.forceLayout()
        console.log(what)
        for (let row = 0; row < tree.rows; ++row) {
            const cells = [0, 1].map(column => tree.itemAtCell(Qt.point(column, row)))
            console.log(" ", cells.map(cell => cell.display + (cell.selected ? "+" : "") + (cell.current ? "*" : "")).join(" "))
        }
        for (const path of [[0], [0, 0], [1]]) {
            const index = nodes.index(path, 0)
            const cell = tree.cellAtIndex(index)
            console.log(" ", path, cell.x, cell.y, tree.columnAtIndex(index), tree.rowAtIndex(index), tree.itemAtIndex(index).display, tree.index(cell.y, cell.x).row, tree.index(cell.y, cell.x).column)
        }
        console.log(" ", tree.currentRow, tree.currentColumn)
    }
    Component.onCompleted: {
        tree.expand(0)
        show("as in the model")
        tree.moveColumn(0, 1)
        show("moved")
        chosen.setCurrentIndex(nodes.index([1], 0), ItemSelectionModel.ClearAndSelect)
        show("B")
        chosen.setCurrentIndex(nodes.index([0, 0], 1), ItemSelectionModel.ClearAndSelect)
        show("size of A1")
        tree.clearColumnReordering()
        show("back")
        Qt.quit()
    }
}
