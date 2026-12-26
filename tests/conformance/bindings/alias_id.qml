import QtQuick

Item {
    property alias leaf: child
    Item { id: child; width: 12 }

    Component.onCompleted: {
        console.log(leaf === child, leaf.width)
        leaf.width++
        console.log(child.width)
        Qt.quit()
    }
}
