import QtQuick

Item {
    id: box
    ParallelAnimation {
        id: group
        onStarted: console.log("start")
        onStopped: console.log("stop", box.x, box.y)
        onFinished: { console.log("finish", box.x, box.y); Qt.quit() }
        SequentialAnimation {
            NumberAnimation { target: box; property: "x"; to: 12; duration: 16 }
            ScriptAction { script: console.log("x", box.x) }
        }
        SequentialAnimation {
            NumberAnimation { target: box; property: "y"; to: 24; duration: 48 }
            ScriptAction { script: console.log("y", box.y) }
        }
    }

    Component.onCompleted: {
        group.start()
    }
}
