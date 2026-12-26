import QtQuick

Item {
    id: root
    property int src: 1
    x: src
    Behavior on x {
        id: b
        enabled: root.src === 3
        NumberAnimation {
            duration: 1000
            Component.onCompleted: console.log("made", b.targetValue)
            onRunningChanged: console.log("run", running)
        }
    }
    Component.onCompleted: {
        for (let n = 2; n <= 4; ++n) {
            src = n
            console.log(n, x, b.enabled, !!b.animation, b.targetValue)
        }
        Qt.quit()
    }
}
