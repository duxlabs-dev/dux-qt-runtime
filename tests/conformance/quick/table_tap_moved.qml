import QtQuick
import QtQml.Models
import Qt.labs.qmlmodels
Window {
    id: root
    visible: true; width: 200; height: 100
    property var input: ["call move", "call select", "click 25 16", "call report", "call select", "click 85 16", "call report"]
    TableView {
        id: table
        anchors.fill: parent
        model: TableModel {
            id: cells
            TableModelColumn { display: "a" }
            TableModelColumn { display: "b" }
            rows: [{ a: "a0", b: "b0" }]
        }
        editTriggers: TableView.SelectedTapped
        selectionModel: ItemSelectionModel { id: chosen }
        delegate: Item {
            required property string display
            required property bool selected
            required property bool editing
            implicitWidth: 60; implicitHeight: 32
            TableView.editDelegate: Item {
                required property string display
                Component.onCompleted: console.log("editor", display)
            }
        }
    }
    function move() {
        table.moveColumn(0, 1)
        table.forceLayout()
    }
    function select() {
        chosen.select(cells.index(0, 0), ItemSelectionModel.ClearAndSelect)
        report()
    }
    function report() {
        const shown = [0, 1].map(column => table.itemAtCell(Qt.point(column, 0)))
        console.log(shown.map(cell => cell.display + (cell.editing ? "?" : cell.selected ? "+" : "")).join(" "))
    }
}
