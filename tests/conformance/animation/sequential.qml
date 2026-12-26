import QtQuick

Item {
    id: box
    SequentialAnimation {
        id: seq
        onStarted: console.log("start")
        onStopped: console.log("stop", box.x)
        onFinished: { console.log("finish", box.x); Qt.quit() }
        ScriptAction { script: console.log("one", box.x) }
        NumberAnimation { target: box; property: "x"; to: 20; duration: 24 }
        ScriptAction { script: console.log("two", box.x) }
        PropertyAction { target: box; property: "x"; value: 30 }
        ScriptAction { script: console.log("three", box.x) }
    }

    Component.onCompleted: {
        seq.start()
        console.log("returned", x)
    }
}
