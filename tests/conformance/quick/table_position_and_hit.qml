import QtQuick

Item {
    component Table: TableView {
        id: table
        required property real rowSize
        width: 100
        height: 82
        model: 40
        delegate: Item { implicitWidth: 30; implicitHeight: table.rowSize }
    }
    Table { id: halves; rowSize: 20.5 }
    Table { id: whole; rowSize: 20 }

    function cell(text, p) { console.log(text, p.x, p.y) }
    function moved(text) {
        whole.forceLayout()
        console.log(text, whole.contentX, whole.contentY)
    }

    Component.onCompleted: {
        halves.forceLayout()
        cell("whole pixels", halves.cellAtPosition(0, 20.7))
        cell("point", halves.cellAtPosition(Qt.point(0, 20.7)))
        cell("just left", halves.cellAtPosition(-0.5, 5))
        cell("point just left", halves.cellAtPosition(Qt.point(-0.5, 5)))
        whole.forceLayout()
        whole.positionViewAtCell(0, 10, TableView.AlignTop)
        moved("top")
        whole.positionViewAtCell(0, 20, TableView.AlignBottom)
        moved("bottom")
        whole.positionViewAtCell(0, 10, TableView.AlignTop, Qt.point(0, 7))
        moved("offset")
        whole.positionViewAtCell(Qt.point(0, 30), TableView.AlignTop, Qt.point(0, 3))
        moved("point")
        Qt.quit()
    }
}
