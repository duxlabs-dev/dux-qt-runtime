import QtQuick
Item {
    TableView {
        id:t; width: 155; height: 78
        model:12
        rowHeightProvider: row => 20
        columnWidthProvider: column => 90
        delegate:Item { implicitWidth: 50;implicitHeight: 30 }
    }
    function report() {
        t.forceLayout()
        console.log(t.rows,t.columns,t.contentWidth,t.contentHeight,t.topRow,t.bottomRow,t.contentY)
        console.log(t.rowHeight(0),t.rowHeight(1),t.rowHeight(2),t.isRowLoaded(1),t.isRowLoaded(2),t.implicitRowHeight(1))
    }
    Component.onCompleted: {
        t.animate=false
        report(); t.positionViewAtRow(6,TableView.AlignTop);report()
        Qt.quit()
    }
}
