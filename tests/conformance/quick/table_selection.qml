import QtQuick
import QtQml.Models
Item {
    ListModel { id: list; ListElement { title: "first" } ListElement { title: "second" } }
    TableView {
        id: t
        width: 120; height: 90
        model: list
        selectionModel: ItemSelectionModel {}
        delegate: Item {
            required property bool selected
            required property bool current
            required property string title
            implicitWidth: 50; implicitHeight: 20
        }
    }
    function show() {
        t.forceLayout()
        let p = t.itemAtCell(Qt.point(0,1))
        console.log(t.rows,t.columns,t.currentRow,t.currentColumn,p.title,p.current,p.selected)
    }
    Component.onCompleted: {
        show()
        let idx = t.index(1,0)
        console.log(idx.row,idx.column,idx.valid,t.rowAtIndex(idx),t.columnAtIndex(idx))
        t.selectionModel.setCurrentIndex(idx,ItemSelectionModel.ClearAndSelect)
        show()
        list.setProperty(1,"title","updated")
        show()
        t.selectionModel.clearSelection()
        show()
        list.append({title:"third"})
        show()
        Qt.quit()
    }
}
