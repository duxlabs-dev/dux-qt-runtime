import QtQuick
import Quickshell
ShellRoot {
    id: root
    property string trace: ""
    function note(s) { trace += s + " " }
    LazyLoader {
        id: lazy
        onLoadingChanged: note("loading" + loading)
        onActiveChanged: note("active" + activeAsync)
        QtObject { Component.onCompleted: note("complete") }
    }
    Loader {
        id: quick
        asynchronous: true
        active: false
        sourceComponent: QtObject { Component.onCompleted: note("unexpected") }
    }
    function start() {
        quick.active = true
        lazy.activeAsync = true
        lazy.active = false
        note("pending" + lazy.loading)
        Qt.callLater(() => {
            quick.active = false
            lazy.activeAsync = false
            note("cancel" + lazy.loading + "/" + quick.status)
            lazy.loading = true
            note("force" + (lazy.item !== null))
            lazy.activeAsync = false
        })
    }
    Timer { running: true; interval: 50; onTriggered: root.start() }
    Timer { running: true; interval: 250; onTriggered: { console.log("TRACE", trace); Qt.quit() } }
}
