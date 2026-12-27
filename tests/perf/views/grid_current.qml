import QtQuick

Count {
    steps: 120
    act: () => v.moveCurrentIndexRight()
    GridView {
        id: v
        anchors.fill: parent
        cellWidth: 100
        cellHeight: 60
        highlight: Rectangle { color: "red" }
        highlightMoveDuration: 0
        model: 100000
        delegate: Entry { width: 100; height: 60 }
    }
}
