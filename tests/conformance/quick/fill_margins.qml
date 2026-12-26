import QtQuick

Item {
    width: 100; height: 60
    Item { id: box; anchors.fill: parent; anchors.margins: 3; anchors.leftMargin: 9 }

    Component.onCompleted: {
        console.log(box.x, box.y, box.width, box.height)
        box.anchors.margins = 5
        console.log(box.x, box.y, box.width, box.height)
        box.anchors.leftMargin = undefined
        console.log(box.x, box.width)
        Qt.quit()
    }
}
