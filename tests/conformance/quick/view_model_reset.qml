// Views whose model starts over, also with as many rows: new items, from the start or where the current one is in sight.
import QtQuick
import Qt.labs.qmlmodels
Item {
    id: root
    function rows(n, t) { var r = []; for (var i = 0; i < n; ++i) r.push({ a: t + i }); return r }
    TableModel { id: tm; TableModelColumn { display: "a" } rows: root.rows(30, "x") }
    component D: Item { required property string display; required property int index; width: 50; height: 20 }
    ListView { id: lv; width: 100; height: 100; cacheBuffer: 0; model: tm; delegate: D {} }
    GridView { id: gv; width: 100; height: 100; cellWidth: 50; cellHeight: 20; cacheBuffer: 0; model: tm; delegate: D {} }
    function show(v) { console.log(v === lv ? "L" : "G", v.count, v.currentIndex, v.currentItem ? v.currentItem.display : null, v.contentY, v.contentHeight, v.indexAt(5, v.contentY + 5), v.itemAtIndex(v.indexAt(5, v.contentY + 5)) ? v.itemAtIndex(v.indexAt(5, v.contentY + 5)).display : null) }
    property int at: 0
    property var steps: [
        () => { lv.contentY = 210; gv.contentY = 90; lv.currentIndex = 12; gv.currentIndex = 9 },
        () => { tm.rows = root.rows(30, "p"); console.log("now"); show(lv); show(gv) },
        () => { tm.rows = root.rows(40, "q"); console.log("now"); show(lv); show(gv) },
        () => { tm.rows = root.rows(8, "r"); console.log("now"); show(lv); show(gv) },
        () => { tm.rows = []; console.log("now"); show(lv); show(gv) },
        () => { tm.rows = root.rows(8, "s"); console.log("now"); show(lv); show(gv) },
    ]
    Timer { interval: 60; repeat: true; running: true; onTriggered: { if (root.at > 1) { show(lv); show(gv) } if (root.at == root.steps.length) return Qt.quit(); console.log("--", root.at); root.steps[root.at++]() } }
}
