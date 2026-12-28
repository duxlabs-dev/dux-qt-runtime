import QtQuick

// A script scrolls lists by fractions while rows come, go and change the length.
Window {
    visible: true
    width: 200
    height: 200
    property bool done: false
    // Each once the last one has had its effect, however long a busy machine takes.
    property var todo: [step, step, step, step, step, grow, show, step, add, show, step, header, show, step, current, show, step, cells, show]
    property int full: 0
    onFrameSwapped: {
        full = all.every(filled) ? full + 1 : 0
        if (full > 1) {
            full = 0
            if (todo.length) todo.shift()(); else done = true
        }
        update()
    }
    // Rows are made ahead in the machine's spare time, and those there are tell the length.
    function filled(l) {
        if (!l.itemAtIndex) return true
        let last = l.count - 1
        while (last >= 0 && !l.itemAtIndex(last)) last--
        const row = l.itemAtIndex(last)
        return last === l.count - 1 || !!row && row.y + row.height > l.contentY + l.height + l.cacheBuffer
    }
    readonly property var all: [a, b, c, d]
    function show() { console.log(all.map(l => l.contentY.toFixed(2)).join(" "), all.map(l => l.contentHeight.toFixed(1)).join(" ")) }
    function step() { all.forEach(l => l.contentY += 13.3); show() }
    function grow() { all.forEach(l => { if (l.itemAtIndex) { const i = l.itemAtIndex(4); if (i) i.height += 7 } }); d.contentHeight += 7.5 }
    function add() { rows.append({ n: 1 }) }
    function header() { a.headerItem.height = 9 }
    function current() { all.forEach(l => { if (l.count) l.currentIndex = 5 }) }
    function cells() { c.cellHeight = 25; d.width = 49 }
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 60; i++) append({ n: i }) } }
    ListView { id: a; width: 50; height: 150; model: rows; header: Item { height: 5 } delegate: Item { required property int index; width: 50; height: 20 + index % 7 } }
    ListView { id: b; x: 50; width: 50; height: 150; model: rows; delegate: Item { width: 50; height: 20 } }
    GridView { id: c; x: 100; width: 50; height: 150; cellWidth: 25; cellHeight: 21; model: rows; delegate: Item { width: 25; height: 20 } }
    Flickable { id: d; x: 150; width: 50; height: 150; contentHeight: 1000 }
}
