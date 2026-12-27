import QtQuick

Count {
    steps: 120
    act: n => v.contentY = n * 35
    ListView {
        id: v
        anchors.fill: parent
        cacheBuffer: 320
        spacing: 2
        model: 100000
        delegate: Entry {}
    }
}
