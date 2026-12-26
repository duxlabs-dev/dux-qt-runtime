import QtQuick
import Quickshell
ShellRoot {
    id: root
    property string trace: ""
    function note(s) { trace += s + " " }
    property int n: 0
    property int twice: n * 2
    onTwiceChanged: note("binding" + twice)
    LazyLoader {
        id: lazy
        onLoadingChanged: note("loading" + loading)
        onActiveChanged: note("active" + active)
        onItemChanged: note("item")
        QtObject {
            Component.onCompleted: {
                note("complete")
                Qt.callLater(() => note("inner"))
            }
        }
    }
    Loader {
        id: quick
        asynchronous: true
        active: false
        onLoaded: note("loaded")
        sourceComponent: QtObject { Component.onCompleted: note("quick") }
    }
    Timer { id: zero; interval: 0; onTriggered: note("timer") }
    function start() {
        lazy.activeAsync = true
        quick.active = true
        n = 3
        note(lazy.loading + "/" + lazy.activeAsync + "/" + lazy.active)
        Qt.callLater(() => note("later"))
        zero.start()
    }
    Timer { running: true; interval: 50; onTriggered: root.start() }
    Timer { running: true; interval: 250; onTriggered: { console.log("TRACE", trace); Qt.quit() } }
}
