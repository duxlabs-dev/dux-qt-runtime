WorkerScript.onMessage = function(message) {
    var rows = message.rows
    rows.setProperty(0, "title", "updated")
    rows.append({title: "b"})
    rows.sync()
    WorkerScript.sendMessage({count: rows.count})
}
