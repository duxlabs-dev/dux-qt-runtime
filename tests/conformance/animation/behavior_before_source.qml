import QtQuick

Item {
    Behavior on x {
        id: b
        NumberAnimation { duration: 0; onRunningChanged: console.log("behavior", running) }
    }
    NumberAnimation on x { id: n; running: false; from: 5; to: 60 }
    Component.onCompleted: {
        x = 25
        console.log(x, b.targetValue)
        n.start()
        n.complete()
        console.log(x, b.targetValue)
        Qt.quit()
    }
}
