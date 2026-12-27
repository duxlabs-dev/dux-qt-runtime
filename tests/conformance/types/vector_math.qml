import QtQuick

Item {
    Component.onCompleted: {
        let a = Qt.vector3d(3, 0, 0), b = Qt.vector3d(0, 4, 0)
        console.log(a.length(), a.normalized(), a.dotProduct(b), a.crossProduct(b), a.plus(b), b.times(2))
        Qt.quit()
    }
}
