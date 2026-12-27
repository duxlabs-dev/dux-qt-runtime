import QtQml
import QtQml.Models
import Qt.labs.qmlmodels
QtObject {
    property TableModel table: TableModel {
        TableModelColumn { display: "name" }
        TableModelColumn { display: "n" }
        rows: [{name:"a",n:1},{name:"b",n:2},{name:"c",n:3}]
    }
    property ItemSelectionModel selected: ItemSelectionModel {
        model: table
        onCurrentChanged: function(i,p) {console.log("current",i.row,i.column,p.row,p.column)}
        onSelectionChanged: function(a,b) {console.log("change",a.length,b.length)}
    }
    function show() {
        let s=selected
        let a=[]
        for(let i of s.selectedIndexes) a.push(i.row+","+i.column)
        console.log(s.hasSelection,s.currentIndex.valid,s.currentIndex.row,s.currentIndex.column,a.join("|"))
        console.log(s.selectedRows().length,s.selectedColumns().length,s.isRowSelected(1),s.columnIntersectsSelection(0),s.isSelected(table.index(0,0)))
    }
    Component.onCompleted: {
        let s=selected
        let m=ItemSelectionModel
        console.log(m.NoUpdate,m.Clear,m.Select,m.Deselect,m.Toggle,m.Current,m.Rows,m.Columns,m.SelectCurrent,m.ToggleCurrent,m.ClearAndSelect)
        show()
        s.setCurrentIndex(table.index(1,1), m.ClearAndSelect | m.Rows)
        show()
        s.select(table.index(0,0),m.Select)
        show()
        s.select(table.index(1,0),m.Toggle)
        show()
        s.select(table.index(0,0),m.ClearAndSelect|m.Columns)
        show()
        s.clear()
        show()
        Qt.quit()
    }
}
