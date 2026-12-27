import QtQml
import QtQml.Models
ItemSelectionModel {
    model: ListModel {
        ListElement { v:"a" }
        ListElement { v:"b" }
        ListElement { v:"c" }
    }
    function show() {
        console.log(currentIndex.row,hasSelection,selectedIndexes.length,selectedRows().length,selectedColumns().length)
        if (hasSelection) {
            let r=selection[0]
            console.log(r.top,r.left,r.bottom,r.right,r.width,r.height,r.valid,r.empty)
        }
    }
    Component.onCompleted: {
        select(model.index(1,0),ItemSelectionModel.Select)
        setCurrentIndex(model.index(2,0),ItemSelectionModel.NoUpdate)
        show()
        model.insert(0,{v:"d"})
        show()
        model.remove(2)
        show()
        clearCurrentIndex()
        show()
        Qt.quit()
    }
}
