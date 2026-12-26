import QtQuick
Item { id: root
  ListModel { id: m; ListElement { t: "a" } ListElement { t: "b" } ListElement { t: "c" } onCountChanged: console.log("count", count); onDataChanged: (a, b, r) => console.log("data", a.row, b.row, r); onRowsInserted: (p, a, b) => console.log("ins", a, b); onRowsRemoved: (p, a, b) => console.log("rem", a, b); onRowsMoved: (p, a, b, q, c) => console.log("mov", a, b, c); onModelReset: console.log("reset") }
  Repeater { model: m; Item { required property string t; required property int index; onTChanged: console.log("t", t); onIndexChanged: console.log("i", t, index) } onItemAdded: (i, o) => console.log("+", i, o.t); onItemRemoved: (i, o) => console.log("-", i, o.t) }
  function look() { let c = []; for (let i = 0; i < m.count; ++i) c.push(m.get(i).t); return c.join() }
  property var ops: ["edit", "remove", "move", "nosync", "look", "role", "main", "look", "clear"]
  function next() { let op = ops.shift(); if (!op) { Qt.quit(); return } console.log("--", op); if (op == "main") { m.append({ t: "main" }); next(); return } w.sendMessage({ op: op, rows: m }) }
  WorkerScript { id: w; source: "worker_model/edit.js"; onMessage: s => { console.log(s, "|", root.look(), m.count, m.count > 5 ? m.get(m.count - 1).extra : ""); root.next() } }
  Component.onCompleted: next()
}
