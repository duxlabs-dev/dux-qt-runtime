import QtQuick

Item {
    SequentialAnimation {
        id: group
        onStarted: console.log("start")
        onStopped: console.log("stop")
        onFinished: console.log("finish")
        ScriptAction { script: console.log("script") }
    }

    Component.onCompleted: {
        group.start()
        console.log("returned", group.running)
        Qt.quit()
    }
}
