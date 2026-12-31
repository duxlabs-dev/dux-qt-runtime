import QtQuick

// What takes no time has a single loop.
Item {
    id: root

    property int v
    onVChanged: console.log("v", v)

    SequentialAnimation {
        running: true; loops: 3
        ScriptAction { script: console.log("a") }
        PropertyAction { target: root; property: "v"; value: 1 }
        NumberAnimation { target: root; property: "v"; to: 2; duration: 0; loops: 3 }
        onFinished: console.log("finished", root.v)
    }
    ParallelAnimation {
        running: true; loops: 3
        ScriptAction { script: console.log("b") }
        ScriptAction { script: console.log("c"); loops: 3 }
        onFinished: console.log("finished", root.v)
    }
    SequentialAnimation {
        running: true; loops: 2
        SequentialAnimation { loops: 3; ScriptAction { script: console.log("inner") } }
        PauseAnimation { duration: 5 }
        onFinished: { console.log("finished", root.v); Qt.quit() }
    }
}
