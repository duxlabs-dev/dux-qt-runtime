import QtQuick

Item {
    id: root
    AnimationController {
        id: ctrl
        animation: NumberAnimation { target: root; property: "x"; from: 0; to: 100; duration: 48 }
    }
    Timer {
        interval: 180; running: true
        onTriggered: { console.log(ctrl.progress, x); Qt.quit() }
    }
    Component.onCompleted: {
        ctrl.progress = 0.5
        ctrl.completeToEnd()
        console.log(ctrl.progress, x)
    }
}
