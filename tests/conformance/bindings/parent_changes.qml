import QtQuick

Item {
    Item { id: a; width: 20 }
    Item { id: b; width: 30 }
    Item { id: leaf; parent: a; width: parent.width / 2 }

    Component.onCompleted: {
        console.log(leaf.width)
        leaf.parent = b
        console.log(leaf.width)
        a.width = 60
        console.log(leaf.width)
        Qt.quit()
    }
}
