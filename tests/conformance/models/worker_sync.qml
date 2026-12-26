import QtQuick
import QtQml.WorkerScript

Item {
    ListModel { id: rows; ListElement { title: "a" } }
    WorkerScript {
        id: worker
        source: "worker_sync/edit.js"
        onMessage: message => {
            console.log(message.count, rows.count, rows.get(0).title, rows.get(1).title)
            Qt.quit()
        }
    }
    Component.onCompleted: {
        console.log("before", rows.count)
        worker.sendMessage({rows: rows})
    }
}
