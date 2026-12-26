import QtQuick
Item {
    id: root
    ListModel { id: lm }
    property int k: 0
    function next() { k++
        if (k == 1) a.sendMessage({op: "add", v: 1, model: lm, who: "a"})
        else if (k == 2) b.sendMessage({op: "add", v: 2, model: lm, who: "b"})
        else if (k == 3) a.sendMessage({op: "add", v: 3, model: lm, who: "a"})
        else { let o = []; for (let i = 0; i < lm.count; i++) o.push(lm.get(i).n); console.log(o); Qt.quit() } }
    WorkerScript { id: a; source: "worker_shared/add.js"; onMessage: m => { console.log("a", JSON.stringify(m), lm.count); root.next() } }
    WorkerScript { id: b; source: "worker_shared/add.js"; onMessage: m => { console.log("b", JSON.stringify(m), lm.count); root.next() } }
    Timer { interval: 300; running: true; onTriggered: root.next() }
    Timer { interval: 3000; running: true; onTriggered: { console.log("late"); Qt.quit() } }
}
