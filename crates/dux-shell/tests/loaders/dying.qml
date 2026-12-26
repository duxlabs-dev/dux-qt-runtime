import QtQuick
import Quickshell
ShellRoot {
    id: root
    property string trace: ""
    function note(s) { trace += s + " " }
    property int source: 1
    property int outside: lazy.item ? lazy.item.value : -1
    onOutsideChanged: note("out" + outside)
    LazyLoader {
        id: lazy
        Item {
            property int value: second.copy
            Item { id: first; property int n: root.source }
            Item {
                id: second
                property int copy: first.n
                onCopyChanged: note("copy" + copy)
            }
            Component.onDestruction: {
                note("destroy" + value)
                root.source++
                note("end" + value)
            }
        }
    }
    function start() {
        lazy.active = true
        note("ready" + outside)
        lazy.active = false
        source++
        note("after" + outside)
    }
    Timer { running: true; interval: 50; onTriggered: root.start() }
    Timer { running: true; interval: 250; onTriggered: { console.log("TRACE", trace); Qt.quit() } }
}
