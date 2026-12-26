import QtQuick

QtObject {
    Component.onCompleted: {
        const q = Qt.quaternion(1, 2, 3, 4)
        console.log(q.length(), q.normalized(), q.conjugated(), q.inverted())
        console.log(q.times(q), q.plus(q), q.minus(q), q.dotProduct(q), q.toVector4d())
        Qt.quit()
    }
}
