import QtQuick
Item { id: root
  WorkerScript { id: w; source: "worker_errors/faults.js"; onMessage: s => { console.log("got", s); ++root.got } onReadyChanged: console.log("ready", ready) }
  WorkerScript { id: none; onMessage: s => console.log("none got", s) }
  property int got: 0
  property var steps: [
    { ready: () => w.ready, then: () => { for (let i = 1; i < 7; ++i) w.sendMessage(i) } },
    { ready: () => got === 3, then: () => none.sendMessage(1) },
    { ready: () => true, then: () => w.source = "worker_errors/thrown.js" },
    { ready: () => w.ready, then: () => w.sendMessage(3) },
    { ready: () => true, then: () => w.source = "worker_errors/faults.js" },
    { ready: () => w.ready, then: () => w.sendMessage(7) },
    { ready: () => got === 4, then: () => w.source = "" },
    { ready: () => !w.ready, then: () => w.sendMessage(7) },
    { ready: () => got === 5, then: () => Qt.quit() }
  ]
  property int at: 0
  Timer { interval: 20; running: true; repeat: true; onTriggered: { const s = steps[at]; if (!s.ready()) return; if (at < 8) console.log("step", at); at++; s.then() } }
}
