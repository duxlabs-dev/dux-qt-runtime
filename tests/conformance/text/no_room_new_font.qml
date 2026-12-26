import QtQuick
Item { width: 400; height: 400; id: root
 component G: Text { font.family: "Google Sans Flex" }
 component S: Item { id: s; property real w: 0; property string str: "Auto"; property int px: 12
  G { id: ty; width: s.w; text: s.str; elide: Text.ElideRight; font.pixelSize: s.px }
  G { id: tz; width: s.w; text: s.str; wrapMode: Text.Wrap; elide: Text.ElideRight; font.pixelSize: s.px }
  function p(n) { console.log(n, [ty, tz].map(t => t.width + "," + t.height + "," + t.implicitWidth + "," + t.implicitHeight + "," + t.lineCount).join(" | ")) } }
 S { id: a; Component.onCompleted: { w = -50; px = 14 } }
 S { id: a2; Component.onCompleted: { px = 14; w = -50 } }
 S { id: b } S { id: c } S { id: d; w: -10 } S { id: e; w: -10 } S { id: f; str: "" } S { id: g; str: "" }  S { id: h; str: "" } S { id: j; str: ""; w: -10 }
 Timer { interval: 100; running: true; onTriggered: { b.w = -50; b.px = 14; c.px = 14; c.w = -50; d.w = 0; d.px = 14; e.px = 14; e.w = 0; f.w = -5; f.str = "Auto"; g.str = "Auto"; g.w = -5; h.str = "Auto"; j.str = "Auto"; t2.start() } }
 Timer { id: t2; interval: 100; onTriggered: { a.p("a"); a2.p("a2"); b.p("b"); c.p("c"); d.p("d"); e.p("e"); f.p("f"); g.p("g"); h.p("h"); j.p("j"); h.w = -7; j.w = 0; j.px = 14; h.px = 14; h.p("h"); j.p("j"); t3.start() } }
 Timer { id: t3; interval: 100; onTriggered: { h.p("h"); j.p("j"); Qt.quit() } }
}
