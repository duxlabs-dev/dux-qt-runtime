import QtQuick
Item {
    component B: Item { width: 20; height: 10 }
    Grid { id: a; width: 33.5; layoutDirection: Qt.RightToLeft; B {} }
    Grid { id: b; width: 33.9; padding: 1.5; spacing: 2.5; layoutDirection: Qt.RightToLeft; B {} B { width: 3.25 } }
    Grid { id: c; layoutDirection: Qt.RightToLeft; B { width: 20.5 } B {} }
    Grid { id: d; layoutDirection: Qt.RightToLeft; rightPadding: 1.75; columns: 2; B { width: 20.5 } B {} B { width: 5.5 } }
    Row { id: e; width: 33.5; layoutDirection: Qt.RightToLeft; B {} }
    Row { id: f; layoutDirection: Qt.RightToLeft; padding: 1.75; B { width: 20.5 } B {} }
    Flow { id: g; width: 33.5; layoutDirection: Qt.RightToLeft; B {} B { width: 3.25 } B {} }
    Flow { id: h; width: 53.75; height: 30; flow: Flow.TopToBottom; padding: 1.75; layoutDirection: Qt.RightToLeft; B {} B { width: 3.25 } B {} }
    Grid { id: i; width: 33.5; layoutDirection: Qt.RightToLeft; horizontalItemAlignment: Grid.AlignHCenter; columns: 1; B {} B { width: 5.25 } }
    function show() { const all = { a, b, c, d, e, f, g, h, i }; for (const n in all) console.log(n, all[n].width, Array.from(all[n].children).map(x => x.x + "," + x.y).join(" ")) }
    Timer { interval: 60; running: true; onTriggered: { show(); a.width = 40.75; g.width = 60.6; Qt.callLater(() => { a.forceLayout(); g.forceLayout(); show(); Qt.quit() }) } }
}
