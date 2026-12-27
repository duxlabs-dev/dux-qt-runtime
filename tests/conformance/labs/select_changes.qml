import QtQml
import QtQml.Models
ItemSelectionModel {
    model: ListModel {
        ListElement { v: 1 }
        ListElement { v: 2 }
        ListElement { v: 3 }
        ListElement { v: 4 }
    }
    onCurrentChanged: function(i,p) {console.log("current",i.row,p.row)}
    onCurrentRowChanged: function(i,p) {console.log("row",i.row,p.row)}
    onSelectionChanged: function(a,b) {console.log("change",currentIndex.row,a.length,b.length)}
    function show() {
        let a=[]
        for (let i of selectedIndexes) a.push(i.row)
        console.log(currentIndex.row,selection.length,a.join(","))
    }
    Component.onCompleted: {
        let m=ItemSelectionModel
        setCurrentIndex(model.index(2,0),m.Select)
        show()
        model.insert(0,{v:0})
        show()
        model.remove(1)
        show()
        model.move(2,0,1)
        show()
        model.remove(0)
        show()
        setCurrentIndex(model.index(2,0),m.Select)
        model.remove(1,2)
        show()
        Qt.quit()
    }
}
