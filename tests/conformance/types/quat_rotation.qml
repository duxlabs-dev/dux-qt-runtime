import QtQuick

QtObject {
    Component.onCompleted: {
        const q = Qt.quaternion(0,0,0,1)
        console.log(q.times(Qt.vector3d(2,3,4)), q.times(2), q.fuzzyEquals(q))
        let m = Qt.matrix4x4()
        m.rotate(q)
        console.log(m)
        console.log(typeof q.toEulerAngles,typeof q.rotatedVector,typeof q.inverted)
        Qt.quit()
    }
}
