//@ pragma UseQApplication
//@ pragma AppId dev.duxlabs.files
pragma ComponentBehavior: Bound
import QtQuick
import Quickshell
import qs.DCommon.FileBrowser
import qs.DCommon.Widgets

ShellRoot {
Item {
    id: root
    width: 470
    readonly property int count: Number(Quickshell.env("ROWS")) || 500
    readonly property int batch: 25
    property int made: 0
    property int kind: 0
    property bool warm: true
    property double begin: 0
    property double creation: 0
    property double teardown: 0
    property double started: 0
    property int checks: 0

    FileListView {
        id: list
        width: 470
        columnIds: ["size", "modified"]
        reuseItems: false
    }
    Item { id: host; width: root.width }
    Component {
        id: simple
        DListItem {
            required property string name
            width: 470; height: 38
            Text { anchors.verticalCenter: parent.verticalCenter; text: parent.name }
        }
    }

    function createBatch() {
        if (made === 0) {
            if (!warm) console.warn("ROWS_BEGIN", kind)
            begin = Date.now()
        }
        const factory = kind === 0 ? list.delegate : simple
        const n = warm ? batch : Math.min(batch, count-made)
        const start = Date.now()
        const rows = []
        for (let i=0; i<n; ++i) {
            const index = made+i
            const name = "record-" + index + ".txt"
            const fields = kind === 0 ? {
                index: index, path: "/folder/"+name, isDir: false, name: name,
                isSymlink: false, symlinkBroken: false, size: 320+index, mtimeMs: 1735689600000,
                ctimeMs: 1735689600000, mode: "0644", owner: "user", iconName: "text-x-generic",
                thumbnail: "", mime: "text/plain", extension: "txt", displayName: name,
                untrusted: false, unreadable: false, hidden: false, model: ({})
            } : {name: name}
            const row = factory.createObject(host, fields)
            if (!row || row.name !== name || row.width !== 470) {
                console.warn("ROWS_FAILED", index, row, row?.width)
                Qt.quit()
                return
            }
            rows.push(row)
            checks += row.height
        }
        started = Date.now()
        creation += started-start
        made += n
        for (let row of rows) row.destroy()
        Qt.callLater(retired)
    }
    function retired() {
        if (host.children.length) { Qt.callLater(retired); return }
        teardown += Date.now()-started
        if (!warm && made < count) { createBatch(); return }
        if (!warm) {
            console.warn("ROWS_END",kind,made,creation,teardown,Date.now()-begin,checks)
            if (++kind === 2) { finish.start(); return }
            warm = true
        } else warm = false
        creation = teardown = made = checks = 0
        Qt.callLater(createBatch)
    }
    // Let the driver take the final CPU sample before the UI process exits.
    Timer { id: finish; interval: 100; onTriggered: Qt.quit() }
    Component.onCompleted: Qt.callLater(createBatch)
}
}
