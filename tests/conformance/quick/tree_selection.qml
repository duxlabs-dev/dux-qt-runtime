import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    TreeModel {
        id: nodes
        TableModelColumn { display: "name" }
        TableModelColumn { display: "size" }
        rows: [
            { name: "A", size: "1", rows: [{ name: "A1", size: "2", rows: [{ name: "leaf", size: "3" }] }, { name: "A2", size: "4" }] },
            { name: "B", size: "5", rows: [{ name: "B1", size: "6" }] },
            { name: "C", size: "7" }
        ]
    }
    TreeView {
        id: tree
        width: 240; height: 240
        model: nodes
        selectionModel: ItemSelectionModel {
            id: chosen
            onCurrentChanged: (now, old) => console.log("current", say(now), "was", say(old))
            onCurrentRowChanged: (now, old) => console.log("current row", say(now), "was", say(old))
            onCurrentColumnChanged: (now, old) => console.log("current column", say(now), "was", say(old))
            onSelectionChanged: (more, less) => console.log("selected", more.map(span), "deselected", less.map(span))
        }
        delegate: Item {
            required property string display
            required property bool selected
            required property bool current
            implicitWidth: 80; implicitHeight: 20
        }
    }
    function at(path, column) { return nodes.index(path, column) }
    function say(index) {
        return index.valid ? (index.parent.valid ? say(index.parent) + "/" : "") + index.row + ":" + index.column : "none"
    }
    function span(range) {
        return "[" + say(range.topLeft) + " " + say(range.bottomRight) + " in " + say(range.parent) + "]"
    }
    function show(what) {
        tree.forceLayout()
        const cells = []
        for (let row = 0; row < tree.rows; ++row) {
            for (let column = 0; column < tree.columns; ++column) {
                const cell = tree.itemAtCell(Qt.point(column, row))
                if (cell.selected || cell.current)
                    cells.push(cell.display + (cell.selected ? "+" : "") + (cell.current ? "*" : ""))
            }
        }
        console.log(what, "|", cells.join(" "), "|", chosen.selectedIndexes.map(say).sort().join(" "))
        console.log(" ", chosen.selection.map(span).join(" "), "|", say(chosen.currentIndex), tree.currentRow, tree.currentColumn)
    }
    Component.onCompleted: {
        const M = ItemSelectionModel
        tree.expand(0)
        chosen.select(at([1], 0), M.ClearAndSelect)
        show("B")
        chosen.select(at([0], 0), M.ClearAndSelect)
        show("A")
        chosen.select(at([0, 0], 0), M.ClearAndSelect)
        show("A1")
        console.log(chosen.isSelected(at([0], 0)), chosen.isSelected(at([0, 0], 0)), chosen.isSelected(at([1, 0], 0)))
        chosen.select(at([0, 1], 0), M.Select | M.Rows)
        show("and the row of A2")
        chosen.select(at([0], 0), M.Select)
        show("and A")
        const both = chosen.selection
        console.log(both[0].contains(at([0], 0)), both[0].contains(at([0, 0], 0)), both[0].intersects(both[2]), both[2].intersects(both[2]))
        chosen.select(at([0, 0], 0), M.Toggle)
        show("without A1")
        chosen.select(at([0, 0], 1), M.ClearAndSelect | M.Columns)
        show("a column below A")
        const a = at([0], 0)
        console.log(chosen.isRowSelected(0), chosen.isRowSelected(0, a), chosen.isColumnSelected(1), chosen.isColumnSelected(1, a))
        console.log(chosen.rowIntersectsSelection(0), chosen.rowIntersectsSelection(0, a), chosen.columnIntersectsSelection(1), chosen.columnIntersectsSelection(1, a))
        console.log(chosen.selectedRows().map(say), chosen.selectedColumns().map(say), chosen.selectedColumns(1).map(say))
        chosen.select(at([0, 1], 0), M.ClearAndSelect | M.Rows)
        console.log(chosen.selectedRows().map(say), chosen.selectedRows(1).map(say), chosen.selectedColumns().map(say))
        chosen.select(both, M.ClearAndSelect)
        show("ranges")
        chosen.setCurrentIndex(at([1], 0), M.ClearAndSelect)
        show("current B")
        chosen.setCurrentIndex(at([0, 1], 0), M.ClearAndSelect)
        show("current A2")
        chosen.setCurrentIndex(at([0, 0, 0], 1), M.Select)
        show("current leaf, not shown")
        tree.expand(1)
        show("A1 open")
        tree.collapse(0)
        show("A closed")
        chosen.setCurrentIndex(at([2], 0), M.NoUpdate)
        show("current C")
        chosen.clear()
        show("nothing")
        Qt.quit()
    }
}
