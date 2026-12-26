import QtQuick

Item {
    id: box
    SpringAnimation {
        id: motion; target: box; property: "x"; to: 16
        spring: 3; damping: 0.6; epsilon: 0.05
        onStarted: console.log("start", box.x)
        onStopped: console.log("stop", box.x)
        onFinished: { console.log("finish", box.x); Qt.quit() }
    }

    Component.onCompleted: {
        motion.start()
        console.log("initial", x)
    }
}
