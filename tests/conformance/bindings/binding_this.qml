import QtQuick

Item {
    width: 9
    Item { id: child; width: 3 }

    Component.onCompleted: {
        child.height = Qt.binding(function() { return this.width * 2 })
        console.log(child.height)
        child.width = 5
        console.log(child.height)
        Qt.quit()
    }
}
