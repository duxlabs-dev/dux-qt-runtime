import QtQuick

// Where the lines of a text are whose line height isn't its fonts': what is added below the last doesn't count for the
// alignment. Links are met at the top of their line.
Item {
    component L: Text { font.family: "Google Sans Flex"; font.pixelSize: 14; textFormat: Text.StyledText; text: "<a href='x'>abc</a><br><a href='y'>def</a>"
        function at(l) { let a = -1, b = -1; for (let y = 0; y < 200; y++) if (linkAt(3, y) === l) { if (a < 0) a = y; b = y } return a }
        function tell(n) { console.log(n, at("x"), at("y"), height, contentHeight, lineCount, baselineOffset) } }
    L { id: a }
    L { id: b; lineHeight: 1.4 }
    L { id: c; lineHeight: 2; height: 100; verticalAlignment: Text.AlignVCenter }
    L { id: d; lineHeight: 0.7 }
    L { id: e; lineHeight: 30; lineHeightMode: Text.FixedHeight }
    L { id: f; lineHeight: 1.4; textFormat: Text.RichText }
    component V: L { verticalAlignment: Text.AlignBottom }
    V { id: g; lineHeight: 1.4 }
    V { id: h; lineHeight: 0.7; height: 60 }
    V { id: i; lineHeight: 30; lineHeightMode: Text.FixedHeight; height: 100 }
    V { id: j; lineHeight: 30; lineHeightMode: Text.FixedHeight }
    V { id: k; lineHeight: 10; lineHeightMode: Text.FixedHeight; height: 100 }
    V { id: l; lineHeight: 1.4; textFormat: Text.RichText; height: 100 }
    V { id: m; lineHeight: 30; lineHeightMode: Text.FixedHeight; textFormat: Text.RichText; height: 100 }
    V { id: n; lineHeight: 1.4; text: "<a href='x'>abc</a><br>"; height: 100 }
    V { id: o; lineHeight: 1.4; font.pixelSize: 11; textFormat: Text.RichText; text: "<a href='x'>abc</a><p>para<br><a href='y'>def</a></p>" }
    Component.onCompleted: { for (const [name, t] of Object.entries({ g, h, i, j, k, l, m, n, o })) t.tell(name); a.tell("a"); b.tell("b"); c.tell("c"); d.tell("d"); e.tell("e"); f.tell("f"); Qt.quit() }
}
