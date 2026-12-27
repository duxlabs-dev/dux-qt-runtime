import QtQml
import Qt.labs.qmlmodels
TableModel {
    TableModelColumn { display:"name"; edit:"name" }
    TableModelColumn { display:"amount" }
    rows: [{name:"alpha",amount:2}, {name:"beta",amount:4}]
    function show() {
        let i=index(0,0)
        console.log(rowCount, columnCount, rows.length, i.valid, i.row, i.column, i.model===this)
        console.log(data(i),data(i,"display"),data(index(0,1),0),i.data(),getRow(0).name)
    }
    Component.onCompleted: {
        show()
        console.log(setData(index(0,0),"new","display"),getRow(0).name)
        appendRow({name:"delta",amount:7})
        insertRow(1,{name:"gamma",amount:1})
        moveRow(3,0)
        show()
        setRow(0,{name:"epsilon",amount:11})
        removeRow(2,2)
        show()
        clear()
        console.log(rowCount,columnCount,rows.length,index(0,0).valid)
        Qt.quit()
    }
}
