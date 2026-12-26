import QtQuick
import QtQml
Item { id: root
  WorkerScript { id: a; source: "worker_order/wait.js"; onMessage: s => { console.log("a", s); if (s == 5) Qt.quit() } }
  WorkerScript { id: b; source: "worker_order/wait.js"; onMessage: s => console.log("b", s) }
  Component.onCompleted: { a.sendMessage({ ms: 30 }); b.sendMessage({ ms: 1 }); a.sendMessage({ ms: 5 });  console.log("sent") }
}
