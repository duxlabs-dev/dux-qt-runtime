var model
WorkerScript.onMessage = function(data) {
    if (data === "commit") {
        model.sync()
        WorkerScript.sendMessage("committed")
    } else {
        model = data
        model.insert(0, {n: 3})
        model.move(2, 0, 1)
        model.remove(2)
        model.set(0, {n: 4})
        WorkerScript.sendMessage("pending")
    }
}
