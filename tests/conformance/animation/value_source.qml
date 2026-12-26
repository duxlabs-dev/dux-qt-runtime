import QtQuick

Item {
    x: 7
    NumberAnimation on x {
        id: n
        from: 12; to: 42; duration: 500
        onStarted: console.log("started", running, x)
        onRunningChanged: console.log("running", running, x)
        onStopped: console.log("stopped", running, x)
        onFinished: console.log("finished", running, x)
    }
    NumberAnimation on y { id: other; running: false; from: 6; to: 7 }
    Component.onCompleted: {
        console.log(n.running, x, other.running, y)
        n.complete()
        console.log(n.running, x)
        Qt.quit()
    }
}
