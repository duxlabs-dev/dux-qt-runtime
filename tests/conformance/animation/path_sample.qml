import QtQuick

Item {
    id: box
    AnimationController {
        id: ctrl
        animation: PathAnimation {
            id: pathAnim
            duration: 1000
            target: box
            orientation: PathAnimation.RightFirst
            anchorPoint: Qt.point(2, 4)
            path: Path {
                startX: 10; startY: 20
                PathLine { x: 70; y: 20 }
                PathLine { x: 70; y: 80 }
            }
        }
    }
    Component.onCompleted: {
        console.log(pathAnim.orientationEntryDuration, pathAnim.orientationExitDuration, pathAnim.endRotation)
        for (let p of [0, 0.25, 0.5, 0.75, 1]) {
            ctrl.progress = p
            console.log(p, Math.round(x), Math.round(y), Math.round(rotation))
        }
        Qt.quit()
    }
}
