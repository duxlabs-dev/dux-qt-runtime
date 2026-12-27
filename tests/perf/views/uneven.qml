import QtQuick

Count {
    steps: 120
    act: n => v.contentY = n * 35
    ListView {
        id: v
        anchors.fill: parent
        model: 100000
        delegate: Entry { height: 24 + index * 7 % 41 }
    }
}
