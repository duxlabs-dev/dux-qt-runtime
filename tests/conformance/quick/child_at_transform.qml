import QtQuick

Item {
    Item { objectName: "box"; x: 20; y: 10; width: 20; height: 10; rotation: 90; transformOrigin: Item.TopLeft }

    Component.onCompleted: {
        console.log(childAt(15, 15), childAt(25, 15))
        Qt.quit()
    }
}
