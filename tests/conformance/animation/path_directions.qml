import QtQuick

Item {
    id: box
    AnimationController {
        id: ctrl
        animation: PathAnimation {
            id: n
            target: box
            duration: 1000
            path: Path {
                startX: 0; startY: 0
                PathLine { x: 100; y: 0 }
                PathLine { x: 100; y: 100 }
                PathLine { x: 0; y: 100 }
                PathLine { x: 0; y: 0 }
            }
        }
    }
    Component.onCompleted: {
        for (let d of [PathAnimation.RightFirst, PathAnimation.LeftFirst, PathAnimation.BottomFirst, PathAnimation.TopFirst]) {
            n.orientation = d
            ctrl.reload()
            for (let p of [0.125, 0.375, 0.625, 0.875]) {
                ctrl.progress = p
                console.log(d, p, Math.round(rotation))
            }
        }
        Qt.quit()
    }
}
