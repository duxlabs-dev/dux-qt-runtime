import QtQuick

QtObject {
    Component.onCompleted: {
        const a = Qt.vector2d(3,4)
        const b = Qt.vector4d(1,2,3,4)
        console.log(a.toVector3d(), a.toVector4d(), b.toVector2d(), b.toVector3d())
        console.log(b.normalized(), b.times(0.25), b.dotProduct(b))
        console.log(a.fuzzyEquals(Qt.vector2d(3.01,4),0.1),a.fuzzyEquals(Qt.vector2d(3.1,4),0.01))
        Qt.quit()
    }
}
