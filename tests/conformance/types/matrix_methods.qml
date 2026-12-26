import QtQuick

QtObject {
    Component.onCompleted: {
        let m = Qt.matrix4x4()
        m.translate(Qt.vector3d(1, 2, 3))
        m.scale(2)
        console.log(m, m.determinant(), m.row(1), m.column(3))
        console.log(m.transposed(), m.inverted(), m.times(Qt.vector3d(1, 2, 3)))
        Qt.quit()
    }
}
