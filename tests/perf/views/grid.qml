import QtQuick

Count {
    steps: 120
    act: n => v.contentY = n * 35
    GridView {
        id: v
        anchors.fill: parent
        cellWidth: 100
        cellHeight: 60
        model: 100000
        delegate: Entry { width: 100; height: 60 }
    }
}
