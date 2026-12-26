//@ pragma UseQApplication
//@ pragma AppId dev.duxlabs.files
pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import qs.DCommon.FileBrowser

ShellRoot {
    FloatingWindow {
        visible: true
        implicitWidth: 600
        implicitHeight: 520
        ListModel { id: entries }

        FileListView {
            id: view
            anchors.fill: parent
            columnIds: ["size", "modified"]
            model: entries
            currentIndex: -1
            cacheBuffer: 0
            reuseItems: false
            Component.onCompleted: {
                for (let i = 0; i < 200; ++i) {
                    const name = "record-" + i + ".txt"
                    entries.append({
                        path: "/folder/" + name, isDir: false, name: name,
                        isSymlink: false, symlinkBroken: false, size: 320+i,
                        mtimeMs: 1735689600000, ctimeMs: 1735689600000,
                        mode: "0644", owner: "user", iconName: "text-x-generic",
                        thumbnail: "", mime: "text/plain", extension: "txt",
                        displayName: name, untrusted: false, unreadable: false, hidden: false
                    })
                }
            }
        }

        // Cross the startup idle collection before measuring the second jump.
        Timer {
            interval: 80
            running: true
            repeat: true
            property int tick: 0
            readonly property int stride: 840
            onTriggered: {
                ++tick
                if (tick === 1)
                    view.contentY = stride
                if (tick === 34) {
                    console.warn("ROWS_BEGIN", view.contentY)
                    view.contentY = 2 * stride
                    view.forceLayout()
                }
                if (tick === 37) {
                    console.warn("ROWS_END", view.contentY, view.count)
                    Qt.quit()
                }
            }
        }
    }
}
