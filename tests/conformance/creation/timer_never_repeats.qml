import QtQuick
Item { id: root
    property var n: [0, 0, 0, 0, 0, 0, 0]
    Timer { interval: 0; running: true; repeat: true; onTriggered: { root.n[0]++; if (root.n[0] == 50) running = false } }
    Timer { interval: 0; running: true; onTriggered: root.n[1]++ }
    Timer { interval: 0; running: true; repeat: true; triggeredOnStart: true; onTriggered: root.n[2]++ }
    Timer { id: later; interval: 0; repeat: true; onTriggered: root.n[3]++ }
    Timer { interval: 1; running: true; repeat: true; onTriggered: root.n[4]++ }
    Timer { id: ch; interval: 50; running: true; repeat: true; onTriggered: { root.n[5]++; if (root.n[5] == 2) interval = 0; } }
    Timer { id: ch2; interval: 0; running: true; repeat: true; onTriggered: { if (++root.n[6] == 9) { console.log(root.n.map(x => x > 9 ? "many" : x), later.running, ch2.running); Qt.quit() } } }
    Timer { interval: 100; running: true; onTriggered: { later.start(); ch2.interval = 30 } }
}
