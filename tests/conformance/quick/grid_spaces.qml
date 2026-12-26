import QtQuick
Item { width: 400; height: 400
 Component { id: gco; Grid { property int n: 0; spacing: 8; Repeater { model: n; Rectangle { width: 5; height: 10 } } } }
 Timer { interval: 100; running: true; onTriggered: {
   for (const [r, c] of [[-1,-1],[-1,1],[-1,2],[-1,3],[-1,4],[-1,6],[1,-1],[2,-1],[3,-1],[1,3],[2,2],[3,3],[4,2],[2,4]])
    for (const f of [Grid.LeftToRight, Grid.TopToBottom]) {
     let s = [];
     for (let n = 0; n < 8; n++) { const g = gco.createObject(null, {rows: r, columns: c, flow: f, n: n}); g.forceLayout(); s.push(((g.width) + "x" + g.height)); }
     console.log(r, c, f, s.join(" "));
    }
   Qt.quit()} }
}
