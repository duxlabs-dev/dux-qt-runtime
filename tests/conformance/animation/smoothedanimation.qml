import QtQuick

Item {
    id: box
    SmoothedAnimation {
        id: motion; target: box; property: "x"; to: 16
        velocity: 100; maximumEasingTime: 40
        onStarted: console.log("start", box.x)
        onStopped: console.log("stop", box.x)
        onFinished: { console.log("finish", box.x); Qt.quit() }
    }

    Component.onCompleted: {
        motion.start()
        console.log("initial", x)
    }
}
