import QtQuick
Item {
    ListModel { id: rows; ListElement { n: 1 } ListElement { n: 2 } }
    WorkerScript {
        id: worker
        source: "worker_sync/ops.js"
        onMessage: function(m) {
            console.log(m, rows.count, rows.get(0).n, rows.get(1).n)
            if (m === "pending") sendMessage("commit")
            else Qt.quit()
        }
    }
    Component.onCompleted: worker.sendMessage(rows)
}
