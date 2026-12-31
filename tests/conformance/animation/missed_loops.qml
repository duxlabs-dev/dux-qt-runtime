import QtQuick

// The program stands still for ten loops. Neither scripts nor handlers run for each of them.
Item {
    id: root

    property var logs: ({})
    property int ticks: -1
    property Item box: Item { onXChanged: root.log("animation of a path", x === 100 ? "end" : "moves") }
    property Item moved: Item {
        onXChanged: root.log("behavior", x === 100 ? "end" : "moves")
        Behavior on x {
            SequentialAnimation {
                loops: 5
                NumberAnimation { duration: 200 }
                ScriptAction { script: root.log("behavior", "a") }
                PauseAnimation { duration: 200 }
                ScriptAction { script: root.log("behavior", "b") }
            }
        }
    }
    property real bare
    property real few
    property real inner
    property int action
    onBareChanged: log("bare", bare === 100 ? "end" : "moves")
    onFewChanged: log("few", few === 100 ? "end" : "moves")
    onInnerChanged: log("inner value", inner === 100 ? "end" : "moves")
    onActionChanged: log("action", action)

    function log(name, what) {
        const l = logs[name] ?? (logs[name] = [])
        if (l[l.length - 1] !== what)
            l.push(what)
    }

    NumberAnimation on bare { from: 0; to: 100; duration: 200; loops: Animation.Infinite }
    NumberAnimation on few {
        from: 0; to: 100; duration: 200; loops: 4
        onStopped: root.log("few", "stopped")
        onFinished: root.log("few", "finished")
    }
    PathAnimation {
        target: root.box; running: true; loops: Animation.Infinite; duration: 200
        path: Path { startX: 0; startY: 0; PathLine { x: 100; y: 50 } }
    }
    SequentialAnimation {
        running: true; loops: Animation.Infinite
        ScriptAction { script: root.log("endless", "a") }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("endless", "b") }
    }
    SequentialAnimation {
        running: true; loops: 5
        ScriptAction { script: root.log("finite", "a") }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("finite", "b") }
        onFinished: root.log("finite", "finished")
    }
    SequentialAnimation {
        running: true; loops: 40
        ScriptAction { script: root.log("not over", "a") }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("not over", "b") }
        onFinished: root.log("not over", "finished")
    }
    SequentialAnimation {
        running: true; loops: Animation.Infinite
        SequentialAnimation {
            loops: 3
            ScriptAction { script: root.log("nested", "i") }
            PauseAnimation { duration: 160 }
            ScriptAction { script: root.log("nested", "j") }
        }
        ScriptAction { script: root.log("nested", "o") }
        PauseAnimation { duration: 100 }
    }
    SequentialAnimation {
        running: true; loops: Animation.Infinite
        NumberAnimation { target: root; property: "inner"; from: 0; to: 100; duration: 80; loops: 3 }
        ScriptAction { script: root.log("inner value", "o") }
        PauseAnimation { duration: 160 }
    }
    ParallelAnimation {
        running: true; loops: Animation.Infinite
        SequentialAnimation {
            ScriptAction { script: root.log("parallel", "a") }
            PauseAnimation { duration: 20 }
            ScriptAction { script: root.log("parallel", "b") }
        }
        SequentialAnimation {
            PauseAnimation { duration: 200 }
            ScriptAction { script: root.log("parallel", "c") }
        }
    }
    SequentialAnimation {
        running: true; loops: Animation.Infinite
        PropertyAction { target: root; property: "action"; value: 1 }
        PauseAnimation { duration: 190 }
        PropertyAction { target: root; property: "action"; value: 2 }
        PauseAnimation { duration: 10 }
    }
    SequentialAnimation {
        id: stopping
        running: true; loops: Animation.Infinite; alwaysRunToEnd: true
        ScriptAction { script: root.log("run to end", "a") }
        PauseAnimation { duration: 200 }
        ScriptAction { script: root.log("run to end", "b") }
        onStopped: root.log("run to end", "stopped")
        onFinished: root.log("run to end", "finished")
    }
    Timer {
        id: ticking
        property int runs
        interval: 20; running: true; repeat: true; triggeredOnStart: true
        onTriggered: if (root.ticks < 1) root.log("timer", ++runs)
    }

    Timer {
        interval: 60; running: true
        onTriggered: {
            stopping.stop()
            ticking.runs = 0
            root.logs = {}
            const began = Date.now()
            while (Date.now() - began < 2040);
            root.ticks = 0
        }
    }
    Component.onCompleted: moved.x = 100
    FrameAnimation {
        running: true
        onTriggered: {
            if (root.ticks < 0 || ++root.ticks < 3)
                return
            for (const name of Object.keys(root.logs).sort())
                console.log(name + ":", root.logs[name].join(" "))
            Qt.quit()
        }
    }
}
