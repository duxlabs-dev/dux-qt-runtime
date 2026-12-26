import QtQuick
Window { id: win; width: 100; height: 100; visible: true
 GridView { id: g; width: 100; height: 100; cellWidth: 50; cellHeight: 25; model: 60; delegate: Item { } onContentYChanged: win.steps++ }
 property int steps: 0
 property int n: 0
 Timer { interval: 400; running: true; repeat: true; onTriggered: { console.log(g.currentIndex, g.contentY, win.steps > 3); if (n === 4) { Qt.quit(); return } win.steps = 0; g.currentIndex = [29, 3, 59, 0][n++]; console.log(g.contentY) } }
}
