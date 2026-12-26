import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Item {
    TableModel {
        id: cells
        TableModelColumn { display: "name" }
        TableModelColumn { display: "size" }
        rows: [{ name: "A", size: 1 }, { name: "B", size: 2 }, { name: "C", size: 3 }]
    }
    TableView {
        id: table
        width: 240; height: 240
        model: cells
        selectionModel: ItemSelectionModel {
            id: chosen
            onSelectionChanged: (more, less) => console.log("selected", more.map(span).join(" "), "deselected", less.map(span).join(" "))
        }
        delegate: Item {
            required property string display
            required property bool selected
            required property bool current
            implicitWidth: 80; implicitHeight: 20
        }
    }
    function span(range) { return [range.top, range.left, range.bottom, range.right].join() }
    function show(what) {
        table.forceLayout()
        const names = []
        for (let row = 0; row < table.rows; ++row) {
            const cell = table.itemAtCell(Qt.point(0, row))
            names.push(cell.display + (cell.selected ? "+" : "") + (cell.current ? "*" : ""))
        }
        console.log(what, "|", names.join(" "), "|", table.currentRow, table.currentColumn)
    }
    Component.onCompleted: {
        const M = ItemSelectionModel
        chosen.setCurrentIndex(cells.index(1, 0), M.Select)
        show("B")
        cells.insertRow(0, { name: "new", size: 0 })
        show("one more before")
        cells.moveRow(2, 0)
        show("to the top")
        cells.appendRow({ name: "last", size: 4 })
        show("one more behind")
        cells.removeRow(0)
        show("without it")
        chosen.select(cells.index(0, 0), M.ClearAndSelect | M.Rows)
        chosen.select(cells.index(1, 0), M.Select)
        chosen.select(cells.index(0, 1), M.ClearAndSelect)
        Qt.quit()
    }
}
