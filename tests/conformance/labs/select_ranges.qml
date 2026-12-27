import QtQml
import QtQml.Models
ItemSelectionModel {
    model: ListModel {
        ListElement { v: 1 }
        ListElement { v: 2 }
        ListElement { v: 3 }
        ListElement { v: 4 }
    }
    function show() {
        let a=[]
        for(let i of selectedIndexes) a.push(i.row)
        console.log(currentIndex.row,selection.length,a.join(","))
    }
    Component.onCompleted: {
        let m = ItemSelectionModel
        select(model.index(1,0),m.Select)
        select(model.index(0,0),m.Select)
        show()
        select(model.index(2,0),m.SelectCurrent)
        show()
        select(model.index(3,0),m.SelectCurrent)
        show()
        let old=selection
        clearSelection()
        show()
        select(old,m.Select)
        show()
        reset()
        show()
        Qt.quit()
    }
}
