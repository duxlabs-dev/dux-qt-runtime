import QtQuick
import QtQuick.Controls.Basic
Item {
    Tumbler {id:t;model:6;delegate: Item {required property int index}}
    SelectionRectangle {id:r}
    Component.onCompleted:{
        console.log(t.count,t.wrap,t.currentIndex,t.currentItem.index,t.currentItem.Tumbler.tumbler===t,t.currentItem.Tumbler.displacement)
        t.currentIndex=4
        console.log(t.currentIndex,t.currentItem.index)
        t.currentIndex=10;console.log(t.currentIndex)
        console.log(r.selectionMode,SelectionRectangle.Auto,SelectionRectangle.Drag,SelectionRectangle.PressAndHold,r.active,r.dragging)
        Qt.quit()
    }
}
