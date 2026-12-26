import QtQuick

Item {
    id: box
    NumberAnimation {
        id: anim; target: box; property: "x"
        from: 0; to: 64; duration: 32
        loops: 1
        alwaysRunToEnd: false
        onStarted: console.log("started", running, box.x)
        onRunningChanged: console.log("running", running, box.x)
        onPausedChanged: console.log("pause", paused)
        onStopped: console.log("stopped", running, box.x)
        onFinished: console.log("finished", running, box.x)
    }
    Timer {
        interval: 180; running: true
        onTriggered: { console.log("final", anim.running, x); Qt.quit() }
    }

    Component.onCompleted: {
        anim.start()
        anim.pause()
        console.log("paused", anim.paused, anim.running)
        anim.resume()
        console.log("returned", anim.running, x)
    }
}
