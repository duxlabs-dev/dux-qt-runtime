import QtQuick

Item {
    id: box
    property real last: 0
    property int rounds: 1
    onXChanged: { if (x < last) rounds++; last = x }
    NumberAnimation {
        id: anim; target: box; property: "x"
        from: 0; to: 64; duration: 100
        loops: 2
        alwaysRunToEnd: false
        onStarted: console.log("started", running, box.x)
        onRunningChanged: console.log("running", running, box.x)
        onPausedChanged: console.log("pause", paused)
        onStopped: console.log("stopped", running, box.x)
        onFinished: console.log("finished", running, box.x)
    }
    Timer {
        interval: 500; running: true
        onTriggered: { console.log("final", anim.running, x, rounds); Qt.quit() }
    }

    Component.onCompleted: {
        anim.start()
        console.log("returned", anim.running, x)
    }
}
