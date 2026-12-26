import QtQuick

Item {
    id: root
    property var old: []
    Component { id: entry; QtObject { property string appId: "test" } }
    Component.onCompleted: {
        const t = entry.createObject(root)
        old = [t]
        t.destroy()
    }
    Timer {
        interval: 50
        running: true
        onTriggered: {
            for (const t of root.old) {
                try { console.log("optional", t?.appId ?? "missing") }
                catch (e) { console.log("optional", e.toString()) }
                try { console.log("read", t.appId) }
                catch (e) { console.log("read", e.toString()) }
                try { t.appId = "other"; console.log("write", t.appId) }
                catch (e) { console.log("write", e.toString()) }
            }
            Qt.quit()
        }
    }
}
