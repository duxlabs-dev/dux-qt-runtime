import QtQuick

Item {
    Component.onCompleted: {
        console.log(Qt.point(1, 2), Qt.rect(1, 2, 3, 4), Qt.size(5, 6), Qt.rgba(0.2, 0.4, 0.6, 1))
        console.log(Qt.vector2d(1,2), Qt.vector3d(1,2,3), Qt.vector4d(1,2,3,4), Qt.quaternion(1,0,0,0))
        console.log(Qt.matrix4x4(), new Date(0), Qt.url("https://example.org"))
        Qt.quit()
    }
}
