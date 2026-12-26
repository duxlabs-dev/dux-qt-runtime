import QtQuick

QtObject {
    Component.onCompleted: {
        let m = Qt.matrix4x4()
        m.rotate(90,Qt.vector3d(0,0,1))
        console.log(m, m.times(Qt.vector3d(1,0,0)))
        let view=Qt.matrix4x4()
        view.lookAt(Qt.vector3d(0,0,10),Qt.vector3d(0,0,0),Qt.vector3d(0,1,0))
        console.log(view, view.fuzzyEquals(view), m.fuzzyEquals(view))
        console.log(m.plus(view), m.minus(view), m.times(2))
        Qt.quit()
    }
}
