import QtQuick

Item {
    Item { id: a }
    Item { id: b }
    Item { id: c }
    NumberAnimation {
        id: n
        targets: [a, b, c]; exclude: [b]; properties: "x, y"
        from: 6; to: 45; duration: 1000
    }
    Component.onCompleted: {
        n.start()
        console.log(a.x, a.y, b.x, b.y, c.x, c.y)
        n.complete()
        console.log(a.x, a.y, b.x, b.y, c.x, c.y)
        Qt.quit()
    }
}
