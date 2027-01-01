import QtQuick

// An animation with `loops: 0` runs until it is stopped and does nothing. In a Behavior or a Transition it is over at once.
Item {
    id: root

    property real v: 5
    property var said: []

    function show(when) { console.log(when, sequence.running, number.running, v, said.join(" ")); said = [] }

    SequentialAnimation {
        id: sequence
        running: true; loops: 0
        ScriptAction { script: root.said.push("script") }
        NumberAnimation { target: root; property: "v"; to: 100; duration: 20 }
        onStarted: root.said.push("started")
        onStopped: root.said.push("stopped")
        onFinished: root.said.push("finished")
    }
    NumberAnimation on v { id: number; to: 100; duration: 20; loops: 0 }
    Item {
        id: box
        Behavior on x { NumberAnimation { id: glide; duration: 20; loops: 0 } }
        states: State { name: "on"; PropertyChanges { box.y: 100 } }
        transitions: Transition { id: change; NumberAnimation { property: "y"; duration: 20; loops: 0 } }
    }
    Component.onCompleted: { box.x = 100; box.state = "on" }
    Timer {
        interval: 100; running: true
        onTriggered: {
            root.show("later:")
            sequence.complete()
            root.show("completed:")
            sequence.stop()
            number.stop()
            root.show("stopped:")
            console.log("box:", box.x, box.y, glide.running, change.running)
            Qt.quit()
        }
    }
}
