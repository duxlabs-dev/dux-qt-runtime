import QtQuick
Item { width: 400; height: 400; id: root; property real w: 0; property real v: 60; property real u: -40
 component T: Text { text: 'It is <b>highly</b> made. Two'; font.family: "Google Sans Flex"; font.pixelSize: 12; textFormat: Text.RichText; wrapMode: Text.WordWrap }
 T { id: a; width: root.w } T { id: b; width: root.v } T { id: c; width: root.u } T { id: d; width: root.w; wrapMode: Text.NoWrap } T { id: e; width: root.v; wrapMode: Text.NoWrap }
 T { id: f; width: root.w; horizontalAlignment: Text.AlignRight } T { id: g; width: root.w; textFormat: Text.StyledText } T { id: h; width: root.v; textFormat: Text.StyledText }
 function p(q) { console.log(q, [a,b,c,d,e,f,g,h].map(t => [t.width, t.height, t.lineCount, Math.round(t.contentWidth), t.contentHeight].join(",")).join(" | ")) }
 property var steps: [() => { w = -40; v = 0; u = 0 }, () => { w = -50; v = -5; u = 50 }, () => { w = 50; u = -1 }, () => { w = -1; u = -2 }, () => { a.text = "ab <b>cd</b> ef"; c.text = a.text }]
 property int at: 0
 Timer { interval: 60; running: true; repeat: true; onTriggered: { p(at); if (at == steps.length) { Qt.quit(); return } steps[at++](); p("now") } }
}
