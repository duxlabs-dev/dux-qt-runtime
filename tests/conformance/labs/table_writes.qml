import QtQml
import Qt.labs.qmlmodels
TableModel {
    TableModelColumn { display:"name" }
    rows: [{name:"A"}]
    Component.onCompleted: {
        let i=index(0,0)
        let r=getRow(0)
        r.name = "test"
        console.log(getRow(0).name)
        console.log(setData(i,"B"),data(i))
        setRow(1,{name:"C"})
        console.log(rowCount, data(index(1,0)),getRow(-1))
        removeRow(2)
        console.log(rowCount)
        Qt.quit()
    }
}
