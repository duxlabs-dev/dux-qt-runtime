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
            property real peak: 0
            onContentYChanged: peak = Math.max(peak, contentY)
            Component.onCompleted: {
                for (let i = 0; i < 10000; ++i) {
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

        Timer { interval: 600; running: true; onTriggered: scroll.running = true }
        Timer { id: finish; interval: 200; onTriggered: Qt.quit() }
        FrameAnimation {
            id: scroll
            property int step: 0
            onTriggered: {
                if (step === 0)
                    console.warn("BEGIN scroll", view.count, view.contentHeight, view.height, view.reuseItems)
                if (step === 850) {
                    running = false
                    if (view.count !== 10000 || view.peak !== 14620 || view.contentY !== 0 || view.reuseItems)
                        console.warn("FAILED scroll")
                    console.warn("FILES scroll", step, view.peak, view.contentY)
                    finish.start()
                    return
                }
                // The same distance in both views, over five trips out and back.
                const at = step % 170
                view.contentY = (at < 85 ? at+1 : 169-at) * 172
                ++step
            }
        }
    }
}
