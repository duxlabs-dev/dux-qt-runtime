import QtQuick

Item {
    id: box
    property int samples: 0
    onXChanged: if (samples < 3) { console.log("sample", samples, x); samples++ }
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
