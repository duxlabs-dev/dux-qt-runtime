WorkerScript.onMessage = function(m) {
  if (m.rows) this.r = m.rows
  let r = m.rows
  console.log("w", m.op, r.count, r.get(0) ? r.get(0).t : null)
  if (m.op == "edit") { r.setProperty(0, "t", "A"); r.append({ t: "z" }); r.insert(1, { t: "i" }); r.sync(); WorkerScript.sendMessage("edited " + r.count) }
  if (m.op == "remove") { r.remove(1); r.append({ t: "y" }); r.sync(); WorkerScript.sendMessage("removed " + r.count) }
  if (m.op == "move") { r.move(0, 2, 1); r.sync(); WorkerScript.sendMessage("moved") }
  if (m.op == "nosync") { r.append({ t: "lost" }); WorkerScript.sendMessage("nosync " + r.count) }
  if (m.op == "role") { r.append({ t: "q", extra: 5, l: [{ x: 1 }] }); r.get(0).t = "viaget"; r.sync(); WorkerScript.sendMessage("role") }
  if (m.op == "clear") { r.clear(); r.append({ t: "new" }); r.sync(); WorkerScript.sendMessage("cleared") }
  if (m.op == "look") { let c = []; for (let i = 0; i < r.count; ++i) c.push(r.get(i).t); WorkerScript.sendMessage("sees " + c) }
}
