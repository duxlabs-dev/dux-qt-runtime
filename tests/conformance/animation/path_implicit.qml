import QtQuick

Item {
    id: box
    x: 20; y: 40
    AnimationController {
        id: ctrl
        animation: PathAnimation {
            target: box
            duration: 1000
            path: Path { PathLine { x: 100; y: 20 } }
        }
    }
    Component.onCompleted: {
        for (let p of [0, 0.5, 1]) {
            ctrl.progress = p
            console.log(p, Math.round(x), Math.round(y))
        }
        Qt.quit()
    }
}
