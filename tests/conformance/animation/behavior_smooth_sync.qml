import QtQuick

Item {
    property bool reversed: false
    Behavior on x {
        SmoothedAnimation {
            velocity: 100; reversingMode: SmoothedAnimation.Sync
            onRunningChanged: { console.log("running", running, x > 0); if (!running) Qt.quit() }
        }
    }
    onXChanged: if (!reversed && x > 0) {
        reversed = true
        x = -16
        console.log("reversed", x === -16)
    }
    Component.onCompleted: x = 16
}
