WorkerScript.onMessage = function(m) { let t = Date.now(); while (Date.now() - t < m.ms); WorkerScript.sendMessage(m.ms) }
