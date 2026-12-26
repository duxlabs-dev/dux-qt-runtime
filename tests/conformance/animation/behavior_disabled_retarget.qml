import QtQuick

Item {
    Behavior on x {
        id: b
        NumberAnimation { duration: 100; onRunningChanged: console.log("running", running, x) }
    }
    Component.onCompleted: {
        x = 50
        b.enabled = false
        x = 40
        console.log("retarget", x, b.targetValue)
        Qt.quit()
    }
}
