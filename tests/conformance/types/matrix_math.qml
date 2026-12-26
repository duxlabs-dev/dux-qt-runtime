import QtQuick

Item {
    Component.onCompleted: {
        let m = Qt.matrix4x4()
        m.translate(Qt.vector3d(2, 3, 0))
        m.scale(2)
        console.log(m.times(Qt.vector3d(1, 2, 0)), m.determinant(), m.inverted().times(Qt.vector3d(4, 7, 0)))
        Qt.quit()
    }
}
