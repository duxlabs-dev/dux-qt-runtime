import QtQuick
import QtQml.WorkerScript
Item {
    WorkerScript {
        id: worker
        source: "worker_copy/work.mjs"
        onReadyChanged: console.log("ready", ready)
        onMessage: message => {
            console.log(message.n, message.arr.join(","), message.date.getTime(), message.scope, message.empty)
            if (message.n === 2) Qt.quit()
        }
    }
    Component.onCompleted: {
        console.log("before", worker.ready)
        let a = {arr: [1,2], date: new Date(500)}
        worker.sendMessage(a)
        a.arr.push(3)
        worker.sendMessage(a)
        console.log("after",a.arr.join(","))
    }
}
