import QtQuick
import QtQuick.Window
Window {
    id: win
    width: 200; height: 200; visible: true
    component M: ListModel { property int n: 0
        function add(k) { for (let i = 0; i < k; i++) append({ v: n++ }) }
        function front(k) { for (let i = 0; i < k; i++) insert(0, { v: n++ }) } }
    Component { id: lv; ListView { id: l; property string log; property var told: []; property int lead; property real at; width: 100; height: 60; cacheBuffer: 0; model: M { } currentIndex: -1
        delegate: Item { required property int index; required property int v; width: 40; height: 20; ListView.onAdd: l.told.push(v); ListView.onRemove: l.log += " -" + v } } }
    Component { id: gv; GridView { id: l; property string log; property var told: []; property int lead; property real at; width: 100; height: 60; cacheBuffer: 0; model: M { } cellWidth: 40; cellHeight: 20; currentIndex: -1
        delegate: Item { required property int index; required property int v; width: 40; height: 20; GridView.onAdd: l.told.push(v); GridView.onRemove: l.log += " -" + v } } }
    property var all: []
    property int step: 0
    Component.onCompleted: { for (const c of [lv, gv]) for (const lead of [-4, -2, 0, 2, 4, 6]) for (const at of [0, 5, 10, 15, 20, 25]) { const v = c.createObject(contentItem, { lead, at }); v.model.add(14); all.push(v) } }
    Timer { interval: 130; running: true; repeat: true; onTriggered: { step++
        for (const v of win.all) {
            if (step == 1) { v.contentY = 40 }
            if (step == 2) { if (v.lead < 0) v.model.front(-v.lead); if (v.lead > 0) v.model.remove(0, v.lead) }
            if (step == 3) v.contentY = v.originY + v.at
            if (step == 4) { v.log = v.contentY + " o" + v.originY + " " + v.indexAt(1, v.contentY + 1) + " |"; v.model.clear(); v.model.add(9) }
            if (step == 5) { let rows = ""; for (let i = 0; i < v.count; i++) { const r = v.itemAtIndex(i); if (r) rows += " " + i + "@" + r.y } console.log(v.cellWidth ? "g" : "l", v.lead, v.at, v.log, "add", v.told.sort((a, b) => a - b).join(" "), "=", v.contentY, "o" + v.originY, rows) }
        }
        if (step == 5) Qt.quit()
    } }
}
