import QtQuick

Item {
    Item { id: a; x: 20; y: 4; scale: 2; transformOrigin: Item.TopLeft }
    Item { id: b; x: 10; y: 5; rotation: 90; transformOrigin: Item.TopLeft }

    Component.onCompleted: {
        console.log(a.mapToItem(b, 2, 3), b.mapFromItem(a, 2, 3))
        console.log(a.mapToItem(b, 0, 0, 10, 20))
        Qt.quit()
    }
}
