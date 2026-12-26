import QtQuick

Item {
    id: box
    x: 20; y: 9
    NumberAnimation { id: n; target: box; property: "x"; from: 3; duration: 100 }
    NumberAnimation on y { id: onY; from: 5; duration: 100 }
    Component.onCompleted: {
        n.start()
        console.log(x, y)
        n.complete()
        onY.complete()
        console.log(x, y)
        Qt.quit()
    }
}
