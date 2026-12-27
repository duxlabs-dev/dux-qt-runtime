import QtQuick

// As with the arrow keys: the highlight and the view go along.
Count {
    steps: 120
    act: () => v.incrementCurrentIndex()
    ListView {
        id: v
        anchors.fill: parent
        highlight: Rectangle { color: "red" }
        highlightMoveDuration: 0
        model: 100000
        delegate: Entry {}
    }
}
