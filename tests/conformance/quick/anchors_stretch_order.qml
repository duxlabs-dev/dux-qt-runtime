import QtQuick

// Between two edges the size changes before the position. Bindings that read both depend on it.
Item {
    id: root
    width: 200
    height: 100

    Item { id: icon; x: 8; y: 4; width: 20; height: 10 }
    Item { id: hint; x: 150; y: 70; width: 40; height: 20 }
    Item {
        id: name
        anchors { left: icon.right; right: hint.left; top: icon.bottom; bottom: hint.top; margins: 2 }
        onXChanged: console.log("x", x, width)
        onYChanged: console.log("y", y, height)
        onWidthChanged: console.log("width", x, width)
        onHeightChanged: console.log("height", y, height)
    }
    Component.onCompleted: {
        console.log("completed")
        icon.width = 40
        icon.height = 30
        hint.x = 160
        console.log(name.x, name.y, name.width, name.height)
        Qt.quit()
    }
}
