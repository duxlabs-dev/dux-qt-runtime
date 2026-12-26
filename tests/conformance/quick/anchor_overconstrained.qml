import QtQuick

Item {
    width: 100
    Item { id: box; width: 20; anchors.left: parent.left; anchors.right: parent.right; anchors.horizontalCenter: parent.horizontalCenter }

    Component.onCompleted: {
        console.log(box.x, box.width)
        Qt.quit()
    }
}
