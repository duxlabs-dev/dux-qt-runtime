import QtQuick

// Most frames bring no new row.
Count {
    steps: 300
    act: n => v.contentY = n * 3
    ListView {
        id: v
        anchors.fill: parent
        model: 100000
        delegate: Entry {}
    }
}
