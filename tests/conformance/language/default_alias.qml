import QtQuick

Item {
    component Box: Item {
        default property alias content: inner.data
        property Item host: Item { id: inner }
    }
    Box { id: box; Item { id: piece } }

    Component.onCompleted: {
        console.log(piece.parent === box.host, box.children.length, box.content.length)
        Qt.quit()
    }
}
