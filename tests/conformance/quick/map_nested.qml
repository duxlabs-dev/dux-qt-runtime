import QtQuick

Item {
    Item {
        x: 10; y: 20; scale: 2; transformOrigin: Item.TopLeft
        Item { id: child; x: 4; y: 5; rotation: 90; transformOrigin: Item.TopLeft }
    }

    Component.onCompleted: {
        let p = child.mapToItem(this, Qt.point(2, 4))
        console.log(p, child.mapFromItem(this, p))
        Qt.quit()
    }
}
