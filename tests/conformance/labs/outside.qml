// Negative rows, columns and locations are outside, not the first.
import QtQml
import QtQml.Models
import QtCore
import Qt.labs.qmlmodels
QtObject {
    property TreeModel tree: TreeModel {
        TableModelColumn { display: "name" }
        rows: [{ name: "a" }]
    }
    property ListModel list: ListModel { ListElement { a: 1 } ListElement { a: 2 } }
    property ItemSelectionModel selection: ItemSelectionModel { model: list }
    Component.onCompleted: {
        console.log([-1, 0, 22, 23].map(i => JSON.stringify(StandardPaths.displayName(i))))
        console.log([-1, 0].map(column => tree.index([0], column).valid))
        selection.select(list.index(0, 0), ItemSelectionModel.Select)
        const range = selection.selection[0]
        const root = list.index(-1, -1)
        console.log(range.contains(0, 0, root), range.contains(-1, 0, root), range.contains(0, -1, root))
        console.log([-1, 0, 1].map(column => selection.selectedRows(column).length), [-1, 0, 1].map(row => selection.selectedColumns(row).length))
        Qt.quit()
    }
}
