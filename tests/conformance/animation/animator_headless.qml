import QtQuick

Item {
    id: box
    XAnimator {
        id: n; target: box; from: 10; to: 40; duration: 100
        onStarted: console.log("start", box.x)
        onStopped: console.log("stop", box.x)
        onFinished: console.log("finished", box.x)
    }
    Component.onCompleted: {
        n.start()
        console.log("initial", x, n.running)
        n.complete()
        console.log("complete", x, n.running)
        Qt.quit()
    }
}
