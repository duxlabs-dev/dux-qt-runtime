import QtQuick
import Quickshell
ShellRoot {
    id: root
    property string trace: ""
    function note(s) { trace += s + " " }
    LazyLoader {
        id: outer
        activeAsync: true
        onActiveChanged: note("active")
        onLoadingChanged: note("loading" + loading)
        Item {
            Component.onCompleted: note("outer")
            Loader {
                sourceComponent: Item { Component.onCompleted: note("child") }
                onLoaded: note("loaded")
            }
            LazyLoader {
                activeAsync: true
                onActiveChanged: note("nested")
                QtObject { Component.onCompleted: note("inner") }
            }
        }
    }
    Component.onCompleted: {
        note("root" + outer.loading + "/" + outer.activeAsync)
        Qt.callLater(() => note("later"))
    }
    Timer { running: true; interval: 250; onTriggered: { console.log("TRACE", trace); Qt.quit() } }
}
