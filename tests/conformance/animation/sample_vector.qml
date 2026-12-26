import QtQuick

Item {
    id: box
    property vector3d v: Qt.vector3d(1, 2, 3)
    AnimationController {
        id: ctrl
        animation: Vector3dAnimation {
            target: box; property: "v"; to: Qt.vector3d(9, 6, 11)
        }
    }
    Component.onCompleted: {
        for (let p of [0.5, 1, 0.25, 0]) {
            ctrl.progress = p
            console.log(p, v.x, v.y, v.z)
        }
        Qt.quit()
    }
}
