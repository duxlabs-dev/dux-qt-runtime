import QtQuick

Window {
    visible: true; width: 300; height: 100
    // Two fingers go past an end and come back without lifting.
    property var input: [].concat(...[
        ["tall", 0, 25, [[0, -20, 6], [0, 20, 9]]], ["tall", 0, 25, [[0, 20, 6], [0, -20, 5]]],
        ["tall", 0, 0, [[0, -20, 6], [0, 20, 9]]], ["tall", 0, 0, [[0, 20, 6], [0, -20, 9]]], ["tall", 0, 50, [[0, -20, 6], [0, 20, 9]]],
        ["tall", 0, 25, [[20, 0, 4]]], ["tall", 0, 25, [[-20, -6, 5]]], ["tall", 0, 25, [[-6, -20, 5]]], ["tall", 0, 0, [[0, -7, 1], [0, -3, 5]]],
        ["wide", 100, 25, [[-20, 0, 6], [20, 0, 9]]], ["wide", 100, 25, [[0, -20, 4]]],
        ["both", 200, 25, [[-20, -20, 6], [20, 20, 9]]], ["both", 200, 25, [[-20, 0, 5]]], ["both", 200, 25, [[-20, -6, 5]]], ["both", 200, 25, [[-6, -20, 5]]]
    ].map(([name, x, at, moves]) => {
        const wheel = "wheel " + (x + 50) + " 50 ";
        const steps = moves.map(([dx, dy, n]) => Array(n).fill([wheel + dx * 2 + " " + dy * 2 + " " + dx + " " + dy + " update", "call report"]));
        return ["call " + name + at, wheel + "0 0 0 0 begin", ...[].concat(...[].concat(...steps)), wheel + "0 0 0 0 end", "call rest"];
    }))
    property Flickable now
    function begin(f, at) { now = f; if (f.contentWidth > 100) f.contentX = at; if (f.contentHeight > 100) f.contentY = at; console.log("# at", at, f.contentWidth, f.contentHeight) }
    function tall0() { begin(tall, 0) }
    function tall25() { begin(tall, 25) }
    function tall50() { begin(tall, 50) }
    function wide25() { begin(wide, 25) }
    function both25() { begin(both, 25) }
    function report() { console.log(now.contentX, now.contentY, now.dragging, now.moving) }
    function rest() { console.log("rests", now.contentX, now.contentY, now.dragging) }
    component Still: Flickable { width: 100; height: 100; contentWidth: 100; contentHeight: 100; boundsBehavior: Flickable.StopAtBounds }
    MouseArea { anchors.fill: parent; onWheel: e => console.log("behind", e.angleDelta.x, e.angleDelta.y) }
    Still { id: tall; contentHeight: 150 }
    Still { id: wide; x: 100; contentWidth: 150 }
    Still { id: both; x: 200; contentWidth: 150; contentHeight: 150 }
}
