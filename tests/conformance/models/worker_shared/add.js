WorkerScript.onMessage = function(m) {
    if (m.op == "add") { m.model.append({n: m.v}); m.model.sync(); WorkerScript.sendMessage({c: m.model.count, who: m.who}) }
}
