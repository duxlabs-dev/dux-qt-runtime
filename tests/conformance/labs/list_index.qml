import QtQml
import QtQml.Models
ListModel {
    ListElement { v:"A" }
    ListElement { v:"B" }
    Component.onCompleted: {
        let i=index(1,0)
        console.log(i.row, i.column, i.valid, i.parent.valid, i.internalId, i.model===this, i.data(), i.data(1), i.data(256))
        console.log(index(2,0).valid,index(-1,0).row,index(0,1).valid)
        console.log(rowCount(),columnCount(),hasIndex(1,0),hasIndex(1,1))
        Qt.quit()
    }
}
