import QtQuick
Item { width: 400; height: 400; id: root
 component G: Text { font.family: "Google Sans Flex"; font.pixelSize: 14 }
 component S: Item { id: s; property real w: 0
  G { id: tx; width: s.w; text: "Auto" }
  G { id: ty; width: s.w; text: "Auto"; elide: Text.ElideRight }
  G { id: tz; width: s.w; text: "Auto"; wrapMode: Text.WordWrap }
  function p(n) { console.log(n, [tx, ty, tz].map(t => t.width + "," + t.height + "," + t.implicitWidth + "," + t.implicitHeight + "," + t.lineCount).join(" | ")) } }
 S { id: a; Component.onCompleted: w = -50 }
 S { id: b } S { id: c } S { id: d; w: -10 } S { id: e; w: -10 } S { id: f; w: 20 } S { id: g; w: 20 }
 Timer { interval: 100; running: true; onTriggered: { b.w = -50; d.w = 0; e.w = -20; f.w = 0; g.w = -5; a.p("a"); b.p("b"); c.p("c"); t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { a.p("a"); b.p("b"); c.p("c"); d.p("d"); e.p("e"); f.p("f"); g.p("g"); d.w = -4; f.w = -4; b.w = 0; t3.start() } }
 Timer { id: t3; interval: 100; onTriggered: { b.p("b"); d.p("d"); f.p("f"); Qt.quit() } }
}
