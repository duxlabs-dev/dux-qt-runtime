import QtQuick

Item {
    Item { id: box; transform: Matrix4x4 { matrix: Qt.matrix4x4(1,0,0,10, 0,1,0,8, 0,0,1,0, 0,0,0,1) } }

    Component.onCompleted: {
        console.log(box.mapToItem(this, 3,4), box.mapFromItem(this, 3,4))
        Qt.quit()
    }
}
