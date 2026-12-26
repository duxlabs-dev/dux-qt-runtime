import QtQuick

Item {
    component Square: Item { height: width }
    Square { id: square; width: 8 }
    property Square selected: square

    Component.onCompleted: {
        console.log(selected === square, selected instanceof Square, selected instanceof Item, selected.height)
        Qt.quit()
    }
}
