import QtQuick

Item {
    id: box
    AnimationController {
        id: ctrl
        animation: NumberAnimation {
            target: box; property: "x"; from: 10; to: 110; duration: 1000
            easing.type: Easing.BezierSpline
            easing.bezierCurve: [0.2, 0.1, 0.8, 0.9, 1, 1]
        }
    }
    Component.onCompleted: {
        for (let p of [0, 0.25, 0.5, 0.75, 1]) {
            ctrl.progress = p
            console.log(p, Math.round(x * 10))
        }
        Qt.quit()
    }
}
