import QtQuick
import Qt.labs.qmlmodels
Item {
    TableModel {
        id: m
        TableModelColumn { display: "a" }
        TableModelColumn { display: "b" }
        rows: [{a:"aa",b:"bb"},{a:"cc",b:"dd"},{a:"ee",b:"ff"}]
    }
    TableView {
        id: t; width: 160; height: 120
        model: m
        columnSpacing: 3; rowSpacing: 2
        delegate: Item {
            required property int row
            required property int column
            required property int index
            required property string display
            implicitWidth: column===0 ? 42 : 50
            implicitHeight: 20 + row
        }
    }
    function show(){
        let x=t.itemAtCell(Qt.point(1,1))
        console.log(t.rows,t.columns,t.contentWidth,t.contentHeight,t.leftColumn,t.rightColumn,t.topRow,t.bottomRow)
        if (x) console.log(x.row,x.column,x.index,x.display,x.x,x.y,x.width,x.height,x.TableView.view===t)
        console.log(t.columnWidth(1),t.rowHeight(1),t.explicitColumnWidth(1),t.implicitColumnWidth(1),t.cellAtPosition(Qt.point(55,30)).x,t.cellAtPosition(Qt.point(55,30)).y)
    }
    Component.onCompleted:{
        console.log(t.rows,t.columns,t.currentRow,t.currentColumn,t.reuseItems,t.animate,t.selectionBehavior,t.selectionMode,t.editTriggers,t.syncDirection)
        t.forceLayout();show()
        t.setColumnWidth(1,64);t.setRowHeight(1,32);t.forceLayout();show()
        Qt.quit()
    }
}
