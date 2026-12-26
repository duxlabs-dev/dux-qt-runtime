import QtQuick

Item {
    id: box
    rotation: 20
    AnimationController {
        id: ctrl
        animation: PathAnimation {
            duration: 1000
            target: box
            orientation: PathAnimation.TopFirst
            orientationEntryDuration: 400
            orientationExitDuration: 400
            endRotation: 10
            path: Path { startX: 0; startY: 0; PathLine { x: 100; y: 0 } }
        }
    }
    Component.onCompleted: {
        for (let p of [0, 0.2, 0.5, 0.8, 1]) {
            ctrl.progress = p
            console.log(p, Math.round(x), Math.round(rotation))
        }
        Qt.quit()
    }
}
