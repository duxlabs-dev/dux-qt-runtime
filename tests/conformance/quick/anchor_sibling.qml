import QtQuick

Item {
    Item { id: a; x: 10; y: 5; width: 20; height: 9 }
    Item { id: b; anchors.left: a.right; anchors.top: a.bottom; anchors.margins: 4 }

    Component.onCompleted: {
        console.log(b.x, b.y)
        a.width = 11
        a.y = 2
        console.log(b.x, b.y)
        Qt.quit()
    }
}
