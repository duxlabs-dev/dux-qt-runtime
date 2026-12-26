import QtQuick

Item {
    id: box
    NumberAnimation {
        id: n
        target: box; property: "x"; to: 1
        onRunningChanged: console.log("running", running, paused)
        onPausedChanged: console.log("paused", running, paused)
        onStopped: console.log("stopped", running, paused)
        onFinished: console.log("finished", running, paused)
    }
    Component.onCompleted: {
        n.pause()
        console.log("idle", n.paused)
        n.start()
        n.pause()
        n.stop()
        console.log("stopped", n.paused)
        n.start()
        n.pause()
        n.complete()
        console.log("complete", x, n.paused)
        Qt.quit()
    }
}
