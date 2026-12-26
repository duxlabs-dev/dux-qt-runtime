import QtQuick

Item {
    id: box
    x: 2; y: 1
    AnimationController {
        id: ctrl
        animation: ParallelAnimation {
            NumberAnimation { target: box; property: "x"; from: 0; to: 100; duration: 250 }
            NumberAnimation { target: box; property: "y"; to: 101; duration: 250 }
        }
    }
    Component.onCompleted: {
        for (let p of [0.25, 0.75, 0.5, 1, 0.75, 0, 0.5]) {
            ctrl.progress = p
            console.log(p, x, y)
        }
        Qt.quit()
    }
}
