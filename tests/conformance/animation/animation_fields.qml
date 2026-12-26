import QtQuick

Item {
    id: box
    property point point: Qt.point(2, 3)
    NumberAnimation { id: a; target: box; property: "point.x"; from: 6; to: 8 }
    Component.onCompleted: {
        a.start()
        console.log(point.x, point.y)
        a.complete()
        console.log(point.x, point.y)
        Qt.quit()
    }
}
