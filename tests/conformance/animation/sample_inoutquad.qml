import QtQuick

Item {
    id: box
    AnimationController {
        id: controller
        animation: NumberAnimation {
            target: box; property: "x"; from: 0; to: 100
            duration: 1000; easing.type: Easing.InOutQuad
        }
    }

    Component.onCompleted: {
        for (let p of [0, 0.25, 0.5, 0.75, 1]) {
            controller.progress = p
            console.log(p, x)
        }
        Qt.quit()
    }
}
