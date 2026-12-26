import QtQuick

Item {
    Item { id: child; x: 2; y: 4; width: 10; height: 20; rotation: 90; scale: 2 }

    Component.onCompleted: {
        console.log(childrenRect, child.mapToItem(this, Qt.rect(0,0,10,20)))
        Qt.quit()
    }
}
