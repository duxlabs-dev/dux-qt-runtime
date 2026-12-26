import QtQuick
Item { id: r; width: 300; height: 200
  function p(n, t) { console.log(n, "h", t.height, "lines", t.lineCount, t.truncated, "ch", t.contentHeight, t.contentWidth > 0); console.log(n, "  iw", t.implicitWidth > 20, t.implicitHeight, t.height, t.lineCount, t.truncated, t.contentHeight, t.contentWidth > 0) }
  component P: Text { font.family: "Google Sans Flex"; font.pixelSize: 16; elide: Text.ElideRight; text: "Select File" }
  P { id: a; width: 0 } P { id: b; width: -5 } P { id: c; width: -5 } P { id: d; width: 0 } P { id: e; width: -5 } P { id: f; width: 0 } P { id: g; width: r.width - 340 } P { id: h; anchors.left: r.left; anchors.right: s.right; anchors.rightMargin: 40 }
  Item { id: s; width: 0 } Item { id: s2; width: 0; P { id: i; width: s2.width - 40 } } P { id: j; width: 0; visible: false } P { id: k; width: 0; font.pixelSize: 15 } Row { id: rw; width: 0; P { id: l; width: rw.width - 20 } }
  P { id: m; width: 50 } P { id: n; width: 50 } P { id: o; width: -5 }
  Component.onCompleted: { a.width = -40; p("a", a); b.width = -40; p("b", b); c.width = 0; p("c", c); d.width = -40; d.text = "Other File"; p("d", d); p("e", e); e.width = -9; p("e2", e); p("f", f); f.width = -4; p("f2", f); f.width = 0; p("f3", f); p("g", g); p("h", h); p("i", i); j.visible = true; p("j", j); k.font.pixelSize = 16; p("k", k); p("l", l); m.width = -4; p("m", m); n.width = 0; p("n", n); o.text = "Other File"; p("o", o); Qt.quit() } }
