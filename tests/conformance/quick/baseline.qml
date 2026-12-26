import QtQuick

Item {
    Item { id: a; y: 10; baselineOffset: 8 }
    Item { id: b; baselineOffset: 3; anchors.baseline: a.baseline; anchors.baselineOffset: 2 }

    Component.onCompleted: {
        console.log(b.y)
        a.baselineOffset = 14
        console.log(b.y)
        b.baselineOffset = 5
        console.log(b.y)
        Qt.quit()
    }
}
