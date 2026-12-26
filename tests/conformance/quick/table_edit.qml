import QtQuick
import Qt.labs.qmlmodels
Window {
    TableView {
        id: t
        width: 100; height: 100
        model: TableModel {
            TableModelColumn { display: "label" }
            rows: [{label: "one"},{label:"two"}]
        }
        delegate: Item {
            required property bool editing
            implicitWidth: 80; implicitHeight: 25
            TableView.editDelegate: Item {
                required property int row
                Component.onCompleted: console.log("editor",row,TableView.view === t)
                TableView.onCommit: console.log("commit")
            }
        }
    }
    Component.onCompleted: {
        t.forceLayout()
        let idx=t.index(1,0), d=t.itemAtIndex(idx)
        console.log(d.editing)
        t.edit(idx)
        console.log(d.editing)
        t.closeEditor()
        console.log(d.editing)
        Qt.quit()
    }
}
