import QtQuick
Window {
    visible: true
    id: root
    width: 100; height: 100
    function s(p) { return [p.implicitWidth, p.implicitHeight, p.width, p.height].join() + " | " + Array.from(p.children).map(c => [c.x, c.y].join()).join(" "); }
    Column { id: c; spacing: 3; Item { width: -5; height: 10 } Item { width: 5; height: 10 } Item { width: 5; height: -4 } Item { width: 0; height: 7 } Item { width: 5; height: 6 } Item { width: 7; height: 0 } Item { width: -9; height: 6 } }
    Row { id: r; spacing: 3; Item { width: -5; height: 10 } Item { width: 5; height: 10 } Item { width: 5; height: -4 } Item { width: 0; height: 7 } Item { width: 5; height: 6 } Item { width: 5; height: -20 } }
    Grid { id: g; columns: 2; spacing: 3; Item { width: -5; height: 10 } Item { width: 5; height: 10 } Item { width: 5; height: -4 } Item { width: 0; height: 7 } Item { width: 5; height: 6 } }
    Flow { id: f; width: 20; spacing: 3; Item { width: -5; height: 10 } Item { width: 5; height: 10 } Item { width: 5; height: -4 } Item { width: 0; height: 7 } Item { width: 15; height: 6 } Item { width: -8; height: 6 } }
    Column { id: n; Item { width: -5; height: 10 } }
    Row { id: rtl; width: 50; layoutDirection: Qt.RightToLeft; Item { width: -5; height: 10 } Item { width: 5; height: 10 } }
    Component.onCompleted: t.start()
    Timer { id: t; interval: 30; onTriggered: { for (const p of [c, r, g, f, n, rtl]) console.log(root.s(p)); Qt.quit(); } }
}
