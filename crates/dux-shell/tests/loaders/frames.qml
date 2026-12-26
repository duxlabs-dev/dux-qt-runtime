import QtQuick
import Quickshell
ShellRoot {
    id: root
    property string trace: ""
    function note(s) { trace += s + " " }
    LazyLoader {
        id: one
        QtObject { Component.onCompleted: note("one") }
    }
    LazyLoader {
        id: two
        QtObject { Component.onCompleted: note("two") }
    }
    FrameAnimation {
        running: true
        onTriggered: {
            if (root.trace.length === 0) {
                note("frame")
                one.loading = true
                two.activeAsync = true
                Qt.callLater(() => note("later"))
            } else if (one.active && two.active) {
                note("readyFrame")
                running = false
            }
        }
    }
    Timer { running: true; interval: 250; onTriggered: { console.log("TRACE", trace); Qt.quit() } }
}
