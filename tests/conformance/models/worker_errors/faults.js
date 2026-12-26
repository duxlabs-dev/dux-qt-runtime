console.log("in c")
WorkerScript.onMessage = function(m) {
  if (m == 1) nothere()
  if (m == 2) throw new Error("mine")
  if (m == 3) throw "text"
  if (m == 4) root.x = 1
  if (m == 5) WorkerScript.sendMessage(Qt.md5 ? "md5" : "none")
  if (m == 6) { WorkerScript.sendMessage(); return }
  WorkerScript.sendMessage("done " + m)
}
