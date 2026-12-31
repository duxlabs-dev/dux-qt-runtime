import QtQuick

// A child with `loops: 0` takes no time, also where the program stands still for ten loops, and a spring at its target
// has each loop run its script.
Item {
    id: root

    property var logs: ({ endless: [], finite: [], parallel: [], number: [], "at target": [], "to target": [] })
    property int ticks: -1
    property int open: 2
    property real there: 100
    property real going: 5
    property real still: 5

    component Off: PauseAnimation { duration: 5000; loops: 0 }

    function log(name, what) { logs[name].push(what) }

    SequentialAnimation {
        id: endless
        running: true; loops: Animation.Infinite
        ScriptAction { script: root.log("endless", "a") }
        Off {}
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("endless", "b") }
    }
    SequentialAnimation {
        running: true; loops: 5
        ScriptAction { script: root.log("finite", "a") }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("finite", "b") }
        Off {}
        onFinished: root.log("finite", "finished")
    }
    ParallelAnimation {
        running: true; loops: 5
        Off {}
        SequentialAnimation {
            PauseAnimation { duration: 200 }
            ScriptAction { script: root.log("parallel", "b") }
        }
        onFinished: root.log("parallel", "finished")
    }
    SequentialAnimation {
        running: true; loops: 5
        NumberAnimation { target: root; property: "still"; to: 100; duration: 5000; loops: 0 }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("number", root.still) }
        onFinished: root.log("number", "finished")
    }
    Timer {
        interval: 60; running: true
        onTriggered: {
            const began = Date.now()
            while (Date.now() - began < 2040);
            root.ticks = 0
        }
    }
    FrameAnimation {
        id: frames
        running: true
        onTriggered: if (root.ticks >= 0 && ++root.ticks === 3) {
            running = false
            endless.stop()
            springs.start()
            moving.start()
        }
    }
    SequentialAnimation {
        id: springs
        loops: 4
        SpringAnimation { target: root; property: "there"; to: 100; spring: 20; damping: 1; epsilon: 5 }
        ScriptAction { script: root.log("at target", root.there) }
        onFinished: root.end()
    }
    SequentialAnimation {
        id: moving
        loops: 4
        SpringAnimation { target: root; property: "going"; to: 100; spring: 20; damping: 1; epsilon: 5 }
        ScriptAction { script: root.log("to target", root.going) }
        onFinished: root.end()
    }
    function end() {
        if (--open)
            return
        for (const name in logs)
            console.log(name + ":", logs[name].join(" "))
        Qt.quit()
    }
}
