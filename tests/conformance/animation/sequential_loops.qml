import QtQuick

Item {
    property int count: 0
    SequentialAnimation {
        id: seq; loops: 3
        ScriptAction { script: console.log("a", ++count) }
        PauseAnimation { duration: 5 }
        ScriptAction { script: console.log("b", count) }
        onFinished: { console.log("end", count); Qt.quit() }
    }

    Component.onCompleted: {
        seq.start()
    }
}
