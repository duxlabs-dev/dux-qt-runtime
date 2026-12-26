import QtQuick

Item {
    Item {
        id: box; x: 3; y: 5; width: 24; height: 12
        scale: 2; rotation: 90; transformOrigin: Item.BottomRight
    }

    Component.onCompleted: {
        console.log(box.mapToItem(this, 0, 0), box.mapFromItem(this, 3, 5))
        console.log(box.mapToItem(this, Qt.rect(0, 0, 24, 12)))
        Qt.quit()
    }
}
