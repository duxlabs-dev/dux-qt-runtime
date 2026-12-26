import QtQuick

Item {
    id: box
    NumberAnimation on x {
        id: n
        running: true; paused: true; from: 6; to: 12; duration: 1000
        onStarted: console.log("started", running, paused, box.x)
        onRunningChanged: console.log("running", running, paused, box.x)
        onPausedChanged: console.log("paused", running, paused, box.x)
    }
    Component.onCompleted: {
        console.log("initial", n.paused, n.running, x)
        n.resume()
        n.complete()
        console.log(x)
        Qt.quit()
    }
}
