import QtQuick
import QtQuick.Controls.Basic
import Qt.labs.qmlmodels
Item {
    TableView {
        id: table
        width: 160; height: 120
        model: TableModel {
            TableModelColumn { display: "a" }
            TableModelColumn { display: "b" }
            rows: [{a:"aa",b:"bb"},{a:"cc",b:"dd"},{a:"ee",b:"ff"}]
        }
        columnSpacing: 3; rowSpacing: 2
        delegate: Item { implicitWidth: 42; implicitHeight: 20 }
    }
    HorizontalHeaderView {
        id: h; syncView: table
        width: 160; height: 30
        model: ["One","Two"]
        delegate: Item { required property var modelData; implicitWidth: 12; implicitHeight: 18 }
    }
    VerticalHeaderView {
        id: v; syncView: table
        width: 50; height: 120
        model: ["A","B","C"]
        delegate: Item { required property var modelData; implicitWidth: 20; implicitHeight: 9 }
    }
    function show() {
        table.forceLayout(); h.forceLayout(); v.forceLayout()
        console.log(h.rows,h.columns,h.contentWidth,h.columnSpacing,h.syncDirection,JSON.stringify(h.textRole))
        console.log(v.rows,v.columns,v.contentHeight,v.rowSpacing,v.syncDirection,JSON.stringify(v.textRole))
        let a=h.itemAtCell(Qt.point(1,0)), b=v.itemAtCell(Qt.point(0,2))
        if(a&&b)console.log(a.x,a.width,a.modelData,b.y,b.height,b.modelData)
    }
    Component.onCompleted: {
        show()
        table.setColumnWidth(0,60)
        table.setRowHeight(0,35)
        show()
        Qt.quit()
    }
}
