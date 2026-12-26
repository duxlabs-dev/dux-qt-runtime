import QtQuick
import QtQuick.Window
Window {
    id: root
    visible: true; width: 300; height: 200
    component I: TextInput { font.pixelSize: 12; text: "abc" }
    I { id: a; height: 8 }
    I { id: b; height: 8; verticalAlignment: TextInput.AlignVCenter }
    I { id: c; height: 8; verticalAlignment: TextInput.AlignBottom }
    I { id: d; height: 0 }
    I { id: e; height: -4 }
    I { id: f; height: 13; verticalAlignment: TextInput.AlignVCenter }
    I { id: g; height: 14; verticalAlignment: TextInput.AlignBottom }
    I { id: h; height: 8; autoScroll: false; verticalAlignment: TextInput.AlignBottom }
    I { id: i; height: 20; width: 30; wrapMode: TextInput.Wrap; text: "abc def ghi" }
    I { id: j; height: 20; width: 30; wrapMode: TextInput.Wrap; text: "abc def ghi"; verticalAlignment: TextInput.AlignVCenter }
    I { id: k; height: 20; width: 30; wrapMode: TextInput.Wrap; text: "abc def ghi"; verticalAlignment: TextInput.AlignBottom }
    I { id: l; height: 8; topPadding: 3 }
    I { id: m; height: 8; font.pixelSize: 20 }
    I { id: n; height: 20; width: 30; wrapMode: TextInput.Wrap; text: "abc def ghi"; autoScroll: false; verticalAlignment: TextInput.AlignBottom }
    readonly property var list: [a, b, c, d, e, f, g, h, i, j, k, l, m, n]
    function s(o) { const r = o.cursorRectangle; return [r.y, r.height, o.baselineOffset.toFixed(1), o.contentHeight, o.positionAt(1, 1), o.positionAt(1, 18), o.positionToRectangle(0).y].join() }
    function all(t) { list.forEach((o, n) => console.log("N=" + t + "abcdefghijklmn"[n], s(o))) }
    Timer { interval: 100; running: true; onTriggered: {
        all("1"); list.forEach(o => o.cursorPosition = 0); all("2"); list.forEach(o => o.height = 50); all("3"); list.forEach(o => o.height = 9); all("4"); Qt.quit() } }
}
