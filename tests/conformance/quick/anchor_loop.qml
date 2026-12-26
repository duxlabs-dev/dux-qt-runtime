import QtQuick

Item {
    Item { id: a; width: 10; anchors.left: b.right }
    Item { id: b; width: 5; anchors.left: a.right }

    Component.onCompleted: {
        console.log(a.x, b.x)
        Qt.quit()
    }
}
