import QtQuick

Item {
    property bool reversed: false
    Behavior on x {
        SmoothedAnimation {
            velocity: 100
            onRunningChanged: console.log("running", running)
        }
    }
    onXChanged: if (!reversed && x > 0) {
        reversed = true
        x = -16
        console.log("reversed", x > 0)
        Qt.quit()
    }
    Component.onCompleted: x = 16
}
