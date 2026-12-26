import QtQuick

Item {
    width: 120
    Item { id: box; width: 20; anchors.left: parent.left; anchors.right: parent.right }

    Component.onCompleted: {
        console.log(box.width)
        box.anchors.right = undefined
        width = 150
        console.log(box.width, box.x)
        Qt.quit()
    }
}
