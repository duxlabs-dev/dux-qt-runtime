import QtQuick

QtObject {
    Component.onCompleted: {
        const a = Qt.vector3d(3, 4, 0), b = Qt.vector3d(0, 1, 0)
        console.log(a.plus(b), a.minus(b), a.times(2), a.times(b))
        console.log(a.length(), a.normalized(), a.dotProduct(b), a.crossProduct(b), a.fuzzyEquals(b))
        console.log(a.toVector2d(), a.toVector4d(), a.toVector4d().toVector3d())
        Qt.quit()
    }
}
