import QtQml
import Qt.labs.qmlmodels
TableModel {
    TableModelColumn { display:"x" }
    TableModelColumn { display: function(i) { return rows[i.row].x * 3 } }
    rows: [{x:4}]
    onRowCountChanged: console.log("count",rowCount)
    onRowsChanged: console.log("rows",rows.length)
    Component.onCompleted: {
        console.log(Qt.DisplayRole,Qt.EditRole,Qt.UserRole)
        let i=index(0,0)
        console.log(data(i),data(index(0,1)),data(i,Qt.DisplayRole))
        console.log(setData(i,8,"display"),data(i,"display"),data(index(0,1)))
        appendRow({x:5,y:1})
        console.log(rowCount, getRow(1).x)
        clear()
        Qt.quit()
    }
}
