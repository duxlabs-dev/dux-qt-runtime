import QtQuick

Count {
    steps: 40
    act: n => v.model = 100 + n
    ListView {
        id: v
        anchors.fill: parent
        model: 100
        delegate: Line {}
    }
}
