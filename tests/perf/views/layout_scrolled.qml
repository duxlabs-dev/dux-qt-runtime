import QtQuick

Count {
    steps: 300
    act: n => v.contentY = n * 35
    ListView {
        id: v
        anchors.fill: parent
        model: 100000
        delegate: Line {}
    }
}
